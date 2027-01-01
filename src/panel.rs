use super::*;

pub struct FolderRestore {
    members: Vec<(usize, u32)>,
    started: std::time::Instant,
}

unsafe extern "system" fn collect_handles(h: HWND, data: isize) -> i32 {
    if IsWindowVisible(h) != 0 && IsIconic(h) == 0 {
        (*(data as *mut Vec<usize>)).push(h as usize);
    }
    1
}

fn covers_work_area(rect: RECT, work: RECT) -> bool {
    // Allow a small rounding error on mixed-DPI displays.
    rect.left <= work.left + 2
        && rect.top <= work.top + 2
        && rect.right >= work.right - 2
        && rect.bottom >= work.bottom - 2
}

fn rect_area(rect: RECT) -> u64 {
    (rect.right - rect.left).max(0) as u64 * (rect.bottom - rect.top).max(0) as u64
}

fn rank_rect(zoomed: bool, rect: Option<RECT>, work: Option<RECT>) -> (bool, u64) {
    let covers = zoomed || matches!((rect, work), (Some(r), Some(w)) if covers_work_area(r, w));
    let area = rect.map_or(u64::MAX, rect_area);
    (covers, area)
}

unsafe fn window_rank(h: HWND) -> (bool, u64) {
    let mut monitor: MONITORINFO = zeroed();
    monitor.cbSize = size_of::<MONITORINFO>() as u32;
    let work = (GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut monitor) != 0)
        .then_some(monitor.rcWork);
    let mut rect: RECT = zeroed();
    let mut zoomed = IsZoomed(h) != 0;
    let live_rect = if IsIconic(h) != 0 {
        let mut placement: WINDOWPLACEMENT = zeroed();
        placement.length = size_of::<WINDOWPLACEMENT>() as u32;
        if GetWindowPlacement(h, &mut placement) != 0 {
            if placement.flags & WPF_RESTORETOMAXIMIZED != 0 {
                zoomed = true;
            }
            // Non-tool windows report their restore rectangle in workspace coordinates.
            rect = placement.rcNormalPosition;
            if work.is_some() && (GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW == 0)
            {
                OffsetRect(
                    &mut rect,
                    monitor.rcWork.left - monitor.rcMonitor.left,
                    monitor.rcWork.top - monitor.rcMonitor.top,
                );
            }
            Some(rect)
        } else {
            None
        }
    } else if DwmGetWindowAttribute(
        h,
        DWMWA_EXTENDED_FRAME_BOUNDS as u32,
        (&mut rect as *mut RECT).cast(),
        size_of::<RECT>() as u32,
    ) == 0
        || GetWindowRect(h, &mut rect) != 0
    {
        Some(rect)
    } else {
        None
    };
    rank_rect(zoomed, live_rect, work)
}

unsafe fn position_after(h: HWND, after: HWND) {
    SetWindowPos(
        h,
        after,
        0,
        0,
        0,
        0,
        SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOMOVE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS,
    );
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WatchdogAction {
    Wait,
    Commit,
    Cancel,
}

const WATCHDOG_HELD_STALE_MS: u128 = 200;
const WATCHDOG_ASYNC_FALLBACK_IDLE_MS: u128 = 8_000;

unsafe fn is_topmost(id: usize) -> bool {
    GetWindowLongPtrW(hwnd(id), GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0
}

fn plan_z_links(
    members: &[(usize, bool)],
    visible: &[(usize, bool)],
) -> Vec<(usize, Option<usize>)> {
    let mut topmost_ids = Vec::new();
    let mut normal_ids = Vec::new();
    for &(id, tm) in members {
        if tm {
            topmost_ids.push(id);
        } else {
            normal_ids.push(id);
        }
    }
    let mut visible_topmost = Vec::new();
    let mut visible_normal = Vec::new();
    for &(id, tm) in visible {
        if tm {
            visible_topmost.push(id);
        } else {
            visible_normal.push(id);
        }
    }
    let mut ops = Vec::new();
    // If the foreground lead is topmost, raise the first non-topmost member to
    // the top of the non-topmost band without demoting any topmost window.
    if !topmost_ids.is_empty()
        && !normal_ids.is_empty()
        && members.first().is_some_and(|&(_, tm)| tm)
        && visible_normal.first() != Some(&normal_ids[0])
    {
        ops.push((normal_ids[0], None));
    }
    for (band, vis_band) in [
        (&topmost_ids, &visible_topmost),
        (&normal_ids, &visible_normal),
    ] {
        for pair in band.windows(2) {
            if !vis_band.windows(2).any(|w| w == pair) {
                ops.push((pair[1], Some(pair[0])));
            }
        }
    }
    ops
}

fn resolve_member_from_owners(fg: usize, owners: &[usize], members: &[usize]) -> Option<usize> {
    if fg == 0 {
        return None;
    }
    if members.contains(&fg) {
        return Some(fg);
    }
    owners.iter().copied().find(|id| members.contains(id))
}

unsafe fn member_for_foreground(fg: HWND, members: &[usize]) -> Option<usize> {
    if fg.is_null() {
        return None;
    }
    let fg_id = fg as usize;
    if members.contains(&fg_id) {
        return Some(fg_id);
    }
    let mut owners = Vec::with_capacity(4);
    let root_owner = GetAncestor(fg, GA_ROOTOWNER) as usize;
    if root_owner != 0 {
        owners.push(root_owner);
    }
    let mut cur = GetWindow(fg, GW_OWNER);
    let mut depth = 0;
    while !cur.is_null() && depth < 16 {
        owners.push(cur as usize);
        cur = GetWindow(cur, GW_OWNER);
        depth += 1;
    }
    if let Some(matched) = resolve_member_from_owners(fg_id, &owners, members) {
        return Some(matched);
    }
    members
        .iter()
        .copied()
        .find(|&id| destination(hwnd(id)) == fg)
}

// HWND_TOP without activation can leave the previous foreground window in
// front of a group member. Chain members explicitly within each Z-order band
// without demoting user-pinned topmost windows.
unsafe fn link_members(members: &[usize], visible: &[usize]) {
    let tagged_members: Vec<(usize, bool)> =
        members.iter().map(|&id| (id, is_topmost(id))).collect();
    let tagged_visible: Vec<(usize, bool)> =
        visible.iter().map(|&id| (id, is_topmost(id))).collect();
    for (win, after) in plan_z_links(&tagged_members, &tagged_visible) {
        position_after(hwnd(win), after.map_or(HWND_TOP, hwnd));
    }
}

unsafe fn prioritize_normal(members: &mut [usize]) {
    // Evaluate each window only once, since its state can change during restore.
    // Smaller normal windows come first, followed by larger normal windows,
    // and maximized/fullscreen windows last.
    members.sort_by_cached_key(|&id| window_rank(hwnd(id)));
}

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
            if self.order.folder(self.ids[i]) != 0 {
                return false;
            }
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
    pub fn persist(&mut self) -> bool {
        if self.demo {
            self.error = false;
            return true;
        }
        let mut order_err = false;
        let mut ini_err = false;
        if self.changed {
            if !self.path.as_os_str().is_empty() && self.order.save(&self.path).is_ok() {
                self.changed = false;
            } else {
                order_err = true;
            }
        }
        if self.ini_dirty {
            if !self.path.as_os_str().is_empty()
                && self.features.save(&self.path.with_extension("ini")).is_ok()
            {
                self.ini_dirty = false;
            } else {
                ini_err = true;
            }
        }
        self.error = order_err || ini_err;
        if !self.error {
            self.persist_notified = false;
        }
        !self.error
    }
    pub unsafe fn persist_and_notify(&mut self) {
        if !self.persist() && !self.persist_notified {
            self.persist_notified = true;
            if self.h != 0 {
                notify(i18n::tr(
                    "文件夹或排序保存失败，请检查定序目录写入权限。",
                    "Unable to save folders or order. Please check write permissions for the WindowLoop directory.",
                ));
            }
        }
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
        (self.scale, self.cols, self.rows) = layout::grid(self.ids.len() as i32, sw, sh, dx);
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
            if self.order.folder(self.ids[i]) != 0
                || self.drop_target.is_some_and(|(to, _)| i == to)
            {
                continue;
            }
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
    pub unsafe fn draw(&self) -> bool {
        let ok = paint::render(self, false);
        ValidateRect(hwnd(self.h), null());
        ok
    }
    unsafe fn dismiss_menu(&mut self) {
        self.menu_at = None;
        self.actions.clear();
        self.menu_hover = None;
        self.menu_page = 0;
        self.menu_tracking = false;
        ShowWindow(hwnd(self.menu), SW_HIDE);
    }
    pub unsafe fn on_menu_leave(&mut self) {
        self.menu_tracking = false;
        if self.shown && self.menu_at.is_some() && self.menu_hover.take().is_some() {
            paint::render(self, true);
        }
    }
    pub unsafe fn reveal(&mut self) {
        if !self.shown || !HELD.load(SeqCst) || IsWindowVisible(hwnd(self.h)) != 0 {
            return;
        }
        let pw = self.px(self.width);
        let ph = self.px(self.height);
        if !self.demo && self.features.on(Glass) {
            self.bg_blur =
                paint::capture_blurred_backdrop(self.origin.0, self.origin.1, pw, ph, self.scale);
        }
        if !HELD.load(SeqCst) {
            return;
        }
        self.draw();
        if !HELD.load(SeqCst) {
            return;
        }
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
        // Keep the watchdog timer alive even when GetAsyncKeyState is blocked so we can
        // re-probe async state recovery and avoid permanently wedging the panel.
        let interval = if ALT_ASYNC_OK.load(SeqCst) { 35 } else { 80 };
        SetTimer(hwnd(self.h), 1, interval, None);
    }
    pub unsafe fn watchdog_tick(&mut self) -> WatchdogAction {
        let async_alt = down(VK_MENU) || down(VK_LMENU) || down(VK_RMENU);
        let hook_alt = LALT_DOWN.load(SeqCst) || RALT_DOWN.load(SeqCst);
        self.evaluate_watchdog(async_alt, hook_alt)
    }
    fn evaluate_watchdog(&mut self, async_alt: bool, hook_alt: bool) -> WatchdogAction {
        if async_alt {
            ALT_ASYNC_OK.store(true, SeqCst);
            self.held_released_at = None;
            return WatchdogAction::Wait;
        }
        let async_ok = ALT_ASYNC_OK.load(SeqCst);
        if async_ok || !hook_alt {
            // Only commit if we atomically claim HELD; if the keyboard hook already
            // cleared HELD (e.g. Esc cancel + rapid Alt release), wait for its FINISH.
            if HELD.compare_exchange(true, false, SeqCst, SeqCst).is_ok() {
                self.held_released_at = None;
                return WatchdogAction::Commit;
            }
            let since = *self
                .held_released_at
                .get_or_insert_with(std::time::Instant::now);
            if since.elapsed().as_millis() >= WATCHDOG_HELD_STALE_MS {
                self.held_released_at = None;
                return WatchdogAction::Cancel;
            }
            return WatchdogAction::Wait;
        }
        // Async key state is unreadable while hook still thinks Alt is down.
        // If completely idle with no active menu/edit, cancel after safety timeout.
        self.held_released_at = None;
        if !self.editing
            && self.menu_at.is_none()
            && self
                .last_activity
                .is_some_and(|t| t.elapsed().as_millis() >= WATCHDOG_ASYNC_FALLBACK_IDLE_MS)
            && HELD.compare_exchange(true, false, SeqCst, SeqCst).is_ok()
        {
            LALT_DOWN.store(false, SeqCst);
            RALT_DOWN.store(false, SeqCst);
            return WatchdogAction::Cancel;
        }
        WatchdogAction::Wait
    }
    pub fn record_recent(&mut self, id: usize) {
        let id = self.order.leader(id);
        if id == 0 {
            return;
        }
        self.recent.retain(|&v| v != id);
        self.recent.insert(0, id);
        if self.recent.len() > 64 {
            self.recent.truncate(64);
        }
    }
    pub fn sync_order_to_recent(&mut self) {
        for &id in self.recent.iter().rev() {
            self.order.promote_unpinned(id);
        }
    }
    pub fn seed_recent_from_items(&mut self) {
        self.recent.clear();
        for item in &self.items {
            let leader = self.order.leader(item.id);
            if leader != 0 && !self.recent.contains(&leader) {
                self.recent.push(leader);
                if self.recent.len() >= 64 {
                    break;
                }
            }
        }
    }
    pub unsafe fn resolve_current(&self, fg: HWND) -> usize {
        if !fg.is_null() && IsWindow(fg) != 0 {
            if self.items.iter().any(|w| w.id == fg as usize) {
                return self.order.leader(fg as usize);
            }
            let ro = GetAncestor(fg, GA_ROOTOWNER) as usize;
            if ro != 0 && self.items.iter().any(|w| w.id == ro) {
                return self.order.leader(ro);
            }
            let rt = GetAncestor(fg, GA_ROOT) as usize;
            if rt != 0 && self.items.iter().any(|w| w.id == rt) {
                return self.order.leader(rt);
            }
            let mut fg_pid = 0;
            GetWindowThreadProcessId(fg, &mut fg_pid);
            if fg_pid != 0 && fg_pid != GetCurrentProcessId() {
                let mut first_same_pid = 0;
                for item in &self.items {
                    let mut p = 0;
                    GetWindowThreadProcessId(hwnd(item.id), &mut p);
                    if p == fg_pid {
                        let leader = self.order.leader(item.id);
                        if leader != 0 && leader == self.last_foreground {
                            return leader;
                        }
                        if first_same_pid == 0 {
                            first_same_pid = leader;
                        }
                    }
                }
                if first_same_pid != 0 {
                    return first_same_pid;
                }
            }
        }
        // Fallback when focus is on an overlay/IME/taskbar while the last active app is still open.
        let last = self.order.leader(self.last_foreground);
        if last != 0 && self.ids.contains(&last) {
            let open = self
                .order
                .members(last)
                .into_iter()
                .any(|m| IsWindowVisible(hwnd(m)) != 0 && IsIconic(hwnd(m)) == 0);
            if open {
                return last;
            }
        }
        0
    }
    pub unsafe fn next(&mut self, delta: i32) {
        if !self.shown {
            FOCUS_EPOCH.fetch_add(1, SeqCst);
            self.pending = None;
            KillTimer(hwnd(self.h), 2);
            self.restoring = None;
            KillTimer(hwnd(self.h), TIMER_FOLDER_RESTORE);
            let fg = GetForegroundWindow();
            self.update(scan());
            if self.ids.is_empty() {
                return;
            }
            let current = self.resolve_current(fg);
            if current != 0 {
                self.record_recent(current);
                self.last_foreground = current;
                if self.order.promote_unpinned(current) {
                    self.ids = self.order.active();
                }
            }
            self.sel = first_mru(&self.order, &self.ids, current, &self.recent, delta).unwrap();
            self.layout();
            self.shown = true;
            self.hover = None;
            self.hover_close = None;
            self.press_close = None;
            self.editing = false;
            self.last_activity = Some(std::time::Instant::now());
            self.held_released_at = None;
            SetTimer(hwnd(self.h), 1, 10, None);
            return;
        }
        self.last_activity = Some(std::time::Instant::now());
        self.dismiss_menu();
        if delta.abs() == 200 {
            self.turn_page(delta.signum());
            return;
        }
        self.editing = false;
        if self.press.take().is_some() || self.press_close.take().is_some() {
            ReleaseCapture();
            self.drag = false;
            self.drop_target = None;
            self.previews();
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
        self.last_activity = Some(std::time::Instant::now());
        let pages = self.ids.len().div_ceil(self.cap());
        if pages <= 1 {
            return;
        }
        let page = (self.page() as i32 + dir).rem_euclid(pages as i32) as usize;
        let start = page * self.cap();
        let stop = (start + self.cap()).min(self.ids.len());
        let idx = (start + self.sel % self.cap()).min(stop - 1);
        self.sel = idx;
        self.drop_target = None;
        if !self.drag {
            self.editing = false;
        }
        self.hover = None;
        self.hover_close = None;
        self.previews();
        self.draw();
    }
    unsafe fn activate_card(&mut self, id: usize) {
        if self.order.folder(id) == 0 || !self.features.on(Folders) {
            if IsWindow(hwnd(id)) != 0 {
                self.activate(hwnd(id), false);
            }
            return;
        }
        let mut members: Vec<_> = self
            .order
            .members(id)
            .into_iter()
            .filter(|&member| {
                inspect_window(hwnd(member)).is_some_and(|live| {
                    self.items
                        .iter()
                        .any(|w| w.id == member && w.key == live.key)
                })
            })
            .collect();
        if members.len() > 1 {
            prioritize_normal(&mut members);
        }
        let Some((&first, others)) = members.split_first() else {
            return;
        };
        for &member in others.iter().rev() {
            let h = hwnd(member);
            if IsIconic(h) != 0 {
                ShowWindowAsync(h, SW_RESTORE);
            }
        }
        self.activate(hwnd(first), !others.is_empty());
        if others.is_empty() {
            return;
        }
        link_members(&members, &[]);
        self.restoring = Some(FolderRestore {
            members: members
                .iter()
                .map(|&id| {
                    let mut pid = 0;
                    GetWindowThreadProcessId(hwnd(id), &mut pid);
                    (id, pid)
                })
                .collect(),
            started: std::time::Instant::now(),
        });
        if self.h != 0 {
            SetTimer(hwnd(self.h), TIMER_FOLDER_RESTORE, 65, None);
        }
    }

    pub unsafe fn check_folder_stack(&mut self) {
        let Some(restore) = self.restoring.take() else {
            return;
        };
        if self.h != 0 {
            KillTimer(hwnd(self.h), TIMER_FOLDER_RESTORE);
        }
        let elapsed = restore.started.elapsed().as_millis();
        if elapsed > 500
            || self.shown
            || HELD.load(SeqCst)
            || !ENABLED.load(SeqCst)
            || !self.features.on(Folders)
        {
            return;
        }

        let fg = GetForegroundWindow() as usize;
        let mut waiting = false;
        let mut members = Vec::new();
        for &(id, pid) in &restore.members {
            let h = hwnd(id);
            let mut owner = 0;
            GetWindowThreadProcessId(h, &mut owner);
            if pid == 0 || pid != owner || IsWindowVisible(h) == 0 {
                continue;
            }
            if IsIconic(h) != 0 {
                waiting = true;
            } else {
                members.push(id);
            }
        }
        if let Some(fg_member) = member_for_foreground(hwnd(fg), &members) {
            prioritize_normal(&mut members);
            // Check against the entire desktop, not only relative order inside
            // the folder: an unrelated maximized window can hide the second app.
            let mut visible: Vec<usize> = Vec::new();
            EnumWindows(
                Some(collect_handles),
                (&mut visible as *mut Vec<usize>) as isize,
            );
            if GetForegroundWindow() as usize != fg {
                return;
            }
            if fg_member != members[0] {
                let top = if is_topmost(members[0]) {
                    HWND_TOPMOST
                } else {
                    HWND_TOP
                };
                position_after(hwnd(members[0]), top);
                force_foreground(destination(hwnd(members[0])));
            }
            link_members(&members, &visible);
        } else if !self
            .pending
            .is_some_and(|(_, before, _, _)| fg == before || fg == 0)
        {
            // A new user selection outside the folder takes precedence.
            return;
        }
        if elapsed < 220 || (waiting && elapsed < 420) {
            self.restoring = Some(restore);
            if self.h != 0 {
                SetTimer(hwnd(self.h), TIMER_FOLDER_RESTORE, 65, None);
            }
        }
    }
    unsafe fn activate(&mut self, target: HWND, raise: bool) {
        let before = GetForegroundWindow();
        let mut pid = 0;
        GetWindowThreadProcessId(target, &mut pid);
        if pid == 0 {
            return;
        }
        if IsIconic(target) != 0 {
            ShowWindowAsync(target, SW_RESTORE);
        }
        // Foreground activation alone may do nothing if the lead already has focus.
        if raise {
            let top = if is_topmost(target as usize) {
                HWND_TOPMOST
            } else {
                HWND_TOP
            };
            position_after(target, top);
        }
        let dest = destination(target);
        force_foreground(dest);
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
        force_foreground(dest);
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
        let target_id = if self.items.iter().any(|w| w.id == fg as usize) {
            fg as usize
        } else if !root.is_null() && self.items.iter().any(|w| w.id == root as usize) {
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
                    if self.ids.contains(&self.order.leader(id)) {
                        id
                    } else {
                        return;
                    }
                }
                None => return,
            }
        };
        let target_id = self.order.leader(target_id);
        self.record_recent(target_id);
        if target_id == self.last_foreground {
            return;
        }
        self.last_foreground = target_id;
        if self.order.promote_unpinned(target_id) {
            self.ids = self.order.active();
        }
    }
    pub unsafe fn close_card(&mut self, i: usize, x: i32, y: i32) {
        let Some(&target_id) = self.ids.get(i) else {
            return;
        };
        if self.order.folder(target_id) != 0 {
            return;
        }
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
        self.recent.retain(|&v| v != target_id);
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
        self.shown = false;
        self.last_activity = None;
        self.held_released_at = None;
        KillTimer(hwnd(self.h), 1);
        self.dismiss_menu();
        self.clear_thumbs();
        self.press = None;
        self.press_close = None;
        self.hover = None;
        self.hover_close = None;
        self.drag = false;
        self.drop_target = None;
        if GetCapture() == hwnd(self.h) {
            ReleaseCapture();
        }
        ShowWindow(hwnd(self.h), SW_HIDE);
        self.bg_blur.clear();
        self.backdrop.get_mut().clear();
        if commit && !self.editing && target_id != 0 {
            if self.order.promote_unpinned(target_id) {
                self.ids = self.order.active();
            }
            self.last_foreground = target_id;
            self.record_recent(target_id);
            if !self.demo {
                self.activate_card(target_id);
            }
        }
        if self.changed || self.ini_dirty {
            self.persist_and_notify();
        }
    }
    pub unsafe fn context(&mut self, i: usize, x: i32, y: i32) {
        self.actions = self.context_actions(i);
        if self.actions.is_empty() {
            return;
        }
        let need_panel_redraw = self.hover != Some(i) || self.hover_close.is_some();
        self.menu_page = 0;
        self.menu_hover = None;
        self.menu_tracking = false;
        self.menu_at = Some(i);
        self.editing = true;
        self.hover = Some(i);
        self.hover_close = None;
        let l = x.clamp(6, self.width - folders::MENU_W - 6);
        let t = y.clamp(6, self.height - self.menu_height() - 6);
        self.menu_origin = (self.origin.0 + self.px(l), self.origin.1 + self.px(t));
        // Render and show the context menu immediately before any optional main-panel repaint.
        // Roll back menu state if layered rendering fails so clicks can never hit stale visuals.
        if !paint::render(self, true) {
            self.dismiss_menu();
            if need_panel_redraw {
                self.draw();
            }
            return;
        }
        SetWindowPos(
            hwnd(self.menu),
            HWND_TOPMOST,
            self.menu_origin.0,
            self.menu_origin.1,
            self.px(folders::MENU_W),
            self.px(self.menu_height()),
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        if need_panel_redraw {
            self.draw();
        }
    }
    pub unsafe fn mouse(&mut self, menu: bool, msg: u32, x: i32, y: i32) {
        if !self.shown {
            return;
        }
        self.last_activity = Some(std::time::Instant::now());
        if menu {
            if self.menu_at.is_none() {
                return;
            }
            let rows = self.menu_rows();
            let row = (y - 5).div_euclid(folders::ROW) as usize;
            let hover = (row < rows.len()).then_some(row);
            if msg == WM_MOUSEMOVE {
                if !self.menu_tracking && self.menu != 0 {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd(self.menu),
                        dwHoverTime: 0,
                    };
                    if TrackMouseEvent(&mut tme) != 0 {
                        self.menu_tracking = true;
                    }
                }
                if self.menu_hover != hover {
                    self.menu_hover = hover;
                    paint::render(self, true);
                }
            }
            if msg == WM_LBUTTONDOWN {
                let picked = rows.get(row).map(|(_, a)| *a);
                if picked == Some(Action::More) {
                    self.menu_page =
                        (self.menu_page + 1) % self.actions.len().div_ceil(folders::PER_PAGE);
                    self.menu_hover = None;
                    if !paint::render(self, true) {
                        self.dismiss_menu();
                        self.draw();
                    }
                    return;
                }
                self.dismiss_menu();
                if let Some(action) = picked {
                    self.manage(action);
                }
                self.draw();
            }
            return;
        }
        let hit = self.hit(x, y);
        let close_hit = self.hit_close(x, y);
        match msg {
            WM_RBUTTONDOWN => {
                if let Some(i) = hit {
                    self.context(i, x, y);
                } else {
                    self.dismiss_menu();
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
                    if self.menu_hover.take().is_some() {
                        paint::render(self, true);
                    }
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
                        let next = hit.filter(|&to| to != from).and_then(|to| {
                            let action = self.drop_action(from, to, x, y);
                            let sortable = self.order.pinned(self.ids[from])
                                == self.order.pinned(self.ids[to]);
                            (action.is_some() || sortable).then_some((to, action))
                        });
                        if next != self.drop_target {
                            self.drop_target = next;
                            self.previews();
                            self.draw();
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
                        self.drop_target = None;
                        if let Some(to) = hit.filter(|&to| to != from) {
                            if let Some(action) = self.drop_action(from, to, x, y) {
                                self.manage(action);
                                self.draw();
                                return;
                            } else if self.order.pinned(self.ids[from])
                                == self.order.pinned(self.ids[to])
                            {
                                let id = self.ids[from];
                                self.order.drag(from, to);
                                self.ids = self.order.active();
                                self.sel = self.ids.iter().position(|&v| v == id).unwrap_or(0);
                                if !self.order.sort_recent {
                                    self.changed = true;
                                    self.persist();
                                }
                            }
                        }
                        self.hover = None;
                        self.previews();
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
unsafe fn force_foreground(dest: HWND) {
    SetForegroundWindow(dest);
    if GetForegroundWindow() == dest {
        return;
    }
    // When ForegroundLockTimeout is active (e.g. right after interacting with a browser),
    // briefly attach input queues to transfer foreground cleanly to any window (including Qt5).
    let fg = GetForegroundWindow();
    if fg.is_null() || IsHungAppWindow(fg) == 0 {
        let cur_tid = GetCurrentThreadId();
        let fg_tid = if fg.is_null() {
            0
        } else {
            GetWindowThreadProcessId(fg, null_mut())
        };
        let dst_tid = GetWindowThreadProcessId(dest, null_mut());
        let attach_fg =
            fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(cur_tid, fg_tid, 1) != 0;
        let attach_dst = dst_tid != 0
            && dst_tid != cur_tid
            && dst_tid != fg_tid
            && AttachThreadInput(cur_tid, dst_tid, 1) != 0;
        BringWindowToTop(dest);
        SetForegroundWindow(dest);
        if attach_dst {
            AttachThreadInput(cur_tid, dst_tid, 0);
        }
        if attach_fg {
            AttachThreadInput(cur_tid, fg_tid, 0);
        }
    }
    if GetForegroundWindow() != dest {
        SwitchToThisWindow(dest, 1);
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
    fn full_monitor_and_work_area_count_but_snapped_windows_do_not() {
        let work = RECT {
            left: -1920,
            top: 40,
            right: 0,
            bottom: 1080,
        };
        assert!(covers_work_area(work, work));
        assert!(covers_work_area(RECT { top: 0, ..work }, work));
        assert!(covers_work_area(
            RECT {
                left: -1919,
                bottom: 1079,
                ..work
            },
            work
        ));
        assert!(!covers_work_area(
            RECT {
                right: -960,
                ..work
            },
            work
        ));
        assert!(!covers_work_area(
            RECT {
                left: 0,
                right: 1920,
                ..work
            },
            work
        ));
    }

    #[test]
    fn rank_orders_smaller_normal_ahead_of_larger_and_maximized() {
        let work = RECT {
            left: 0,
            top: 0,
            right: 2560,
            bottom: 1400,
        };
        let large_normal = RECT {
            left: 100,
            top: 80,
            right: 2100,
            bottom: 1280,
        };
        let small_normal = RECT {
            left: 300,
            top: 200,
            right: 1100,
            bottom: 850,
        };
        let mut items = [
            ("max", rank_rect(true, Some(small_normal), Some(work))),
            ("large", rank_rect(false, Some(large_normal), Some(work))),
            ("full", rank_rect(false, Some(work), Some(work))),
            ("small", rank_rect(false, Some(small_normal), Some(work))),
        ];
        items.sort_by_key(|&(_, r)| r);
        let order: Vec<_> = items.iter().map(|&(name, _)| name).collect();
        assert_eq!(order, ["small", "large", "max", "full"]);
    }

    #[test]
    fn center_in_primary_4k_with_right_secondary() {
        let primary = RECT {
            left: 0,
            top: 0,
            right: 3840,
            bottom: 2160,
        };
        let (scale, cols, rows) = layout::grid(6, 3840, 2160, 144);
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
        assert!(
            x >= 0,
            "must not spill into negative-coordinate left monitor"
        );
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
            let (scale, cols, rows) = layout::grid(12, sw, sh, dpi);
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
            let mut s = State {
                ids: vec![1, 2, 3, 4, 5, 6],
                ..Default::default()
            };
            s.layout();
            let pw = s.px(s.width);
            let ph = s.px(s.height);
            assert!(s.origin.0 >= mi.rcWork.left && s.origin.0 + pw <= mi.rcWork.right);
            assert!(s.origin.1 >= mi.rcWork.top && s.origin.1 + ph <= mi.rcWork.bottom);
        }
    }

    #[test]
    fn persist_tracks_ini_and_order_failures_independently() {
        let dir = std::env::temp_dir().join(format!(
            "windowloop-persist-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let order_path = dir.join("WindowLoop.order");
        let ini_tmp = dir.join("WindowLoop.ini.tmp");
        let order_tmp = dir.join("WindowLoop.order.tmp");

        // Block ini.tmp with a directory while order remains writable.
        std::fs::create_dir(&ini_tmp).unwrap();
        let mut s = State {
            path: order_path.clone(),
            ..Default::default()
        };
        s.update(vec![
            Item {
                id: 1,
                title: "A".into(),
                key: "a".into(),
                icon: 0,
            },
            Item {
                id: 2,
                title: "B".into(),
                key: "b".into(),
                icon: 0,
            },
        ]);
        s.order.set_pin(1, true);
        s.features.set(PinMru, false);
        s.changed = true;
        s.ini_dirty = true;

        assert!(!s.persist());
        assert!(s.error, "order success must not mask ini failure");
        assert!(!s.changed, "order succeeded so order dirty flag clears");
        assert!(s.ini_dirty, "ini failed so ini_dirty must stay set");
        assert!(order_path.exists());

        // Remove blocker and retry (exit retry path): ini now succeeds and clears error.
        std::fs::remove_dir(&ini_tmp).unwrap();
        assert!(s.persist());
        assert!(!s.error);
        assert!(!s.ini_dirty);
        assert!(order_path.with_extension("ini").exists());

        // Reverse: block order.tmp while ini is writable.
        std::fs::create_dir(&order_tmp).unwrap();
        s.changed = true;
        s.ini_dirty = true;
        assert!(!s.persist());
        assert!(s.error);
        assert!(s.changed);
        assert!(!s.ini_dirty);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn context_render_failure_rolls_back_menu_state() {
        let mut s = State {
            cols: 2,
            rows: 1,
            width: 524,
            height: 248,
            scale: 1.0,
            shown: true,
            ..Default::default()
        };
        s.update(vec![
            Item {
                id: 1,
                title: "A".into(),
                key: "a".into(),
                icon: 0,
            },
            Item {
                id: 2,
                title: "B".into(),
                key: "b".into(),
                icon: 0,
            },
        ]);
        // s.menu == 0 causes UpdateLayeredWindow / paint::render to fail.
        unsafe { s.context(0, 60, 80) };
        assert_eq!(s.menu_at, None);
        assert!(s.actions.is_empty());
        assert_eq!(s.menu_hover, None);
    }

    #[test]
    fn watchdog_does_not_commit_after_esc_clears_held_and_recovers_when_async_blocked() {
        let mut s = State {
            shown: true,
            last_activity: Some(std::time::Instant::now()),
            ..Default::default()
        };

        // 1. Esc cleared HELD=false before Alt release: watchdog must NOT commit.
        ALT_ASYNC_OK.store(true, SeqCst);
        HELD.store(false, SeqCst);
        assert_eq!(s.evaluate_watchdog(false, false), WatchdogAction::Wait);
        assert!(!HELD.load(SeqCst));

        // 2. Normal lost Alt-up with HELD=true and ALT_ASYNC_OK=true: watchdog claims HELD and commits.
        HELD.store(true, SeqCst);
        assert_eq!(s.evaluate_watchdog(false, false), WatchdogAction::Commit);
        assert!(!HELD.load(SeqCst));

        // 3. Async blocked (ALT_ASYNC_OK=false) recovers to true as soon as async_alt reads true.
        ALT_ASYNC_OK.store(false, SeqCst);
        HELD.store(true, SeqCst);
        assert_eq!(s.evaluate_watchdog(true, true), WatchdogAction::Wait);
        assert!(ALT_ASYNC_OK.load(SeqCst));

        // 4. Async blocked + stuck hook Alt (lost Alt-up on elevated window) cancels after idle timeout.
        ALT_ASYNC_OK.store(false, SeqCst);
        HELD.store(true, SeqCst);
        LALT_DOWN.store(true, SeqCst);
        s.last_activity = Some(std::time::Instant::now() - std::time::Duration::from_secs(9));
        assert_eq!(s.evaluate_watchdog(false, true), WatchdogAction::Cancel);
        assert!(!HELD.load(SeqCst));
        assert!(!LALT_DOWN.load(SeqCst));

        // Clean up global atomics for subsequent tests.
        ALT_ASYNC_OK.store(true, SeqCst);
        HELD.store(false, SeqCst);
        LALT_DOWN.store(false, SeqCst);
        RALT_DOWN.store(false, SeqCst);
    }

    #[test]
    fn z_order_planner_chains_within_bands_and_maps_modal_owners() {
        // Non-topmost pair (e.g. WeChat + Orca): identical direct chaining.
        assert_eq!(
            plan_z_links(&[(10, false), (20, false)], &[]),
            vec![(20, Some(10))]
        );
        // Mixed [normal_small, topmost_mid, normal_big]: links normal_big behind normal_small,
        // never crosses into topmost band.
        assert_eq!(
            plan_z_links(&[(10, false), (30, true), (20, false)], &[]),
            vec![(20, Some(10))]
        );
        // Lead is topmost, followed by two non-topmost windows: raises first normal to HWND_TOP
        // and chains the second behind it, plus chains multiple topmost windows within topmost band.
        assert_eq!(
            plan_z_links(&[(30, true), (31, true), (10, false), (20, false)], &[]),
            vec![(10, None), (31, Some(30)), (20, Some(10))]
        );
        // Modal popup owned by member 10 resolves back to member 10.
        assert_eq!(
            resolve_member_from_owners(999, &[500, 10], &[10, 20]),
            Some(10)
        );
        assert_eq!(resolve_member_from_owners(888, &[777], &[10, 20]), None);
    }
}
