use std::{fs, io, path::Path};
#[derive(Default, Clone, Debug, PartialEq)]
pub struct Slot {
    pub key: String,
    pub id: usize,
    pub pin: bool,
    pub folder: u32,
}
#[derive(Default)]
pub struct Order {
    pub slots: Vec<Slot>,
    pub names: std::collections::BTreeMap<u32, String>,
    pub expand: bool,
    pub ignore_pins: bool,
    pub promote_pinned: bool,
}
impl Order {
    pub fn load(p: &Path) -> Self {
        let mut order = Self::default();
        if let Ok(data) = fs::read_to_string(p) {
            for line in data.lines().take(4096) {
                if let Some((v, k)) = line.split_once('\t') {
                    if let Some(raw) = v.strip_prefix('@') {
                        if let Ok(n) = raw.parse::<u32>() {
                            if n > 0 && !k.trim().is_empty() {
                                order.names.insert(n, k.to_owned());
                            }
                        }
                    } else if (v == "+" || v == "-") && !k.is_empty() {
                        let mut fields = k.split('\t');
                        let key = fields.next().unwrap_or_default();
                        let folder = fields.next().and_then(|n| n.parse().ok()).unwrap_or(0);
                        let hint = fields.next().and_then(|n| n.parse().ok()).unwrap_or(0);
                        order.slots.push(Slot {
                            key: key.into(),
                            folder,
                            id: hint,
                            pin: v == "+",
                        });
                    }
                }
            }
        }
        for slot in &mut order.slots {
            if !order.names.contains_key(&slot.folder) {
                slot.folder = 0;
                slot.id = 0;
            }
        }
        let pinned_folders: std::collections::HashSet<u32> = order
            .slots
            .iter()
            .filter(|s| s.folder != 0 && s.pin)
            .map(|s| s.folder)
            .collect();
        for slot in &mut order.slots {
            if pinned_folders.contains(&slot.folder) {
                slot.pin = true;
            }
        }
        order.normalize();
        order
    }
    pub fn save(&self, p: &Path) -> io::Result<()> {
        let mut out = String::new();
        for (n, name) in &self.names {
            out.push_str(&format!("@{n}\t{name}\n"));
        }
        for s in &self.slots {
            out.push_str(if s.pin { "+\t" } else { "-\t" });
            out.push_str(&s.key);
            if s.folder != 0 {
                // The handle is just a hint for a still-open sibling of the same application.
                out.push_str(&format!("\t{}\t{}", s.folder, s.id));
            }
            out.push('\n');
        }
        let tmp = p.with_extension("order.tmp");
        fs::write(&tmp, out)?;
        fs::rename(tmp, p)
    }
    pub fn normalize(&mut self) {
        if self.ignore_pins {
            return;
        }
        let mut pinned = Vec::with_capacity(self.slots.len());
        let mut unpinned = Vec::with_capacity(self.slots.len());
        for s in self.slots.drain(..) {
            if s.pin {
                pinned.push(s);
            } else {
                unpinned.push(s);
            }
        }
        pinned.extend(unpinned);
        self.slots = pinned;
    }
    fn pin_end(&self) -> usize {
        if self.ignore_pins {
            return 0;
        }
        self.slots.iter().take_while(|s| s.pin).count()
    }
    // First match still-live handles, then use free slots for restarted applications.
    pub fn sync(&mut self, live: &[(usize, String)]) {
        let mut matched = std::collections::HashSet::new();
        for s in &mut self.slots {
            if !live.iter().any(|(id, key)| s.id == *id && *key == s.key) || !matched.insert(s.id) {
                s.id = 0
            }
        }
        for (id, key) in live {
            if self.slots.iter().any(|s| s.id == *id) {
                continue;
            }
            if let Some(s) = self.slots.iter_mut().find(|s| s.id == 0 && s.key == *key) {
                s.id = *id;
            } else {
                self.slots.push(Slot {
                    id: *id,
                    key: key.clone(),
                    pin: false,
                    folder: 0,
                });
            }
        }
        self.slots.retain(|s| s.pin || s.folder != 0 || s.id != 0);
        self.normalize();
    }
    pub fn folder(&self, id: usize) -> u32 {
        if self.expand || id == 0 {
            return 0;
        }
        self.slots
            .iter()
            .find(|s| s.id == id)
            .map_or(0, |s| s.folder)
    }
    pub fn members(&self, id: usize) -> Vec<usize> {
        let n = self.folder(id);
        if n == 0 {
            return vec![id];
        }
        self.slots
            .iter()
            .filter(|s| s.folder == n && s.id != 0)
            .map(|s| s.id)
            .collect()
    }
    pub fn leader(&self, id: usize) -> usize {
        let n = self.folder(id);
        if n == 0 {
            return id;
        }
        self.slots
            .iter()
            .find(|s| s.folder == n && s.id != 0)
            .map_or(id, |s| s.id)
    }
    pub fn create_folder(&mut self, id: usize) -> bool {
        if id == 0 || !self.slots.iter().any(|s| s.id == id && s.folder == 0) {
            return false;
        }
        let n = (1..).find(|n| !self.names.contains_key(n)).unwrap();
        let name = if crate::i18n::is_zh() {
            format!("文件夹 {n}")
        } else {
            format!("Folder {n}")
        };
        self.names.insert(n, name);
        self.join(id, n)
    }
    pub fn merge(&mut self, a: usize, b: usize) -> bool {
        if self.expand
            || a == b
            || a == 0
            || b == 0
            || !self.slots.iter().any(|s| s.id == a && s.folder == 0)
            || !self.create_folder(b)
        {
            return false;
        }
        self.join(a, self.folder(b))
    }
    pub fn join(&mut self, id: usize, n: u32) -> bool {
        if id == 0 || !self.names.contains_key(&n) {
            return false;
        }
        let Some(index) = self.slots.iter().position(|s| s.id == id && s.folder == 0) else {
            return false;
        };
        // Keep the destination in place, respecting the pinned/unpinned boundary.
        let mut slot = self.slots.remove(index);
        slot.folder = n;
        if !self.ignore_pins {
            if let Some(pinned) = self.slots.iter().find(|s| s.folder == n).map(|s| s.pin) {
                slot.pin = pinned;
            }
        }
        let pos = self
            .slots
            .iter()
            .rposition(|s| s.folder == n && (self.ignore_pins || s.pin == slot.pin))
            .map_or(index, |i| i + 1);
        self.slots.insert(pos, slot);
        true
    }
    pub fn remove_member(&mut self, index: usize, n: u32) -> bool {
        let Some(slot) = self.slots.get_mut(index) else {
            return false;
        };
        if slot.folder != n || n == 0 {
            return false;
        }
        slot.folder = 0;
        if !self.slots.iter().any(|s| s.folder == n) {
            self.names.remove(&n);
        }
        true
    }
    pub fn dissolve(&mut self, n: u32) -> bool {
        if self.names.remove(&n).is_none() {
            return false;
        }
        for s in &mut self.slots {
            if s.folder == n {
                s.folder = 0;
            }
        }
        true
    }
    pub fn active(&self) -> Vec<usize> {
        let mut seen = std::collections::HashSet::new();
        self.slots
            .iter()
            .filter(|s| s.id != 0 && (self.expand || s.folder == 0 || seen.insert(s.folder)))
            .map(|s| s.id)
            .collect()
    }
    pub fn pinned(&self, id: usize) -> bool {
        !self.ignore_pins && self.slots.iter().any(|s| s.id == id && s.pin)
    }
    pub fn toggle(&mut self, id: usize) -> bool {
        if self.ignore_pins {
            return false;
        }
        let folder = self.folder(id);
        if folder != 0 {
            let pin = !self.pinned(self.leader(id));
            let (mut group, rest): (Vec<_>, Vec<_>) =
                self.slots.drain(..).partition(|s| s.folder == folder);
            for s in &mut group {
                s.pin = pin;
            }
            self.slots = rest;
            self.slots.splice(self.pin_end()..self.pin_end(), group);
            return true;
        }
        let Some(idx) = self.slots.iter().position(|s| s.id == id) else {
            return false;
        };
        let mut slot = self.slots.remove(idx);
        slot.pin = !slot.pin;
        self.normalize();
        let target = self.pin_end();
        self.slots.insert(target, slot);
        true
    }
    pub fn promote_unpinned(&mut self, id: usize) -> bool {
        let id = self.leader(id);
        let before: Vec<usize> = self.active();
        self.normalize();
        let Some(idx) = self.slots.iter().position(|s| s.id == id) else {
            return self.active() != before;
        };
        let pinned = self.pinned(id);
        if pinned && !self.promote_pinned {
            return self.active() != before;
        }
        let group = self.folder(id);
        if group != 0 {
            let ignore = self.ignore_pins;
            let (moving, rest): (Vec<_>, Vec<_>) = self.slots.drain(..).partition(|s| {
                s.id == id || (s.folder == group && (ignore || s.pin == pinned))
            });
            self.slots = rest;
            let at = if pinned { 0 } else { self.pin_end() };
            self.slots.splice(at..at, moving);
            return self.active() != before;
        }
        let target = if pinned { 0 } else { self.pin_end() };
        if idx == target {
            return self.active() != before;
        }
        let slot = self.slots.remove(idx);
        self.slots.insert(target, slot);
        self.active() != before
    }
    pub fn remove_live(&mut self, id: usize) -> bool {
        let Some(idx) = self.slots.iter().position(|s| s.id == id) else {
            return false;
        };
        if self.slots[idx].pin || self.slots[idx].folder != 0 {
            self.slots[idx].id = 0;
        } else {
            self.slots.remove(idx);
        }
        true
    }
    pub fn drag(&mut self, from: usize, to: usize) {
        let ids = self.active();
        let (Some(&a), Some(&b)) = (ids.get(from), ids.get(to)) else {
            return;
        };
        if a == b || self.pinned(a) != self.pinned(b) {
            return;
        }
        let group = self.folder(a);
        let pinned = self.pinned(a);
        let ignore = self.ignore_pins;
        let (moving, rest): (Vec<_>, Vec<_>) = self.slots.drain(..).partition(|s| {
            s.id == a || (group != 0 && s.folder == group && (ignore || s.pin == pinned))
        });
        self.slots = rest;
        let at = self.slots.iter().position(|s| s.id == b).unwrap() + usize::from(from < to);
        self.slots.splice(at..at, moving);
    }
}
pub fn first(order: &Order, ids: &[usize], current: usize, direction: i32) -> Option<usize> {
    if ids.is_empty() {
        return None;
    }
    let mut pinned = ids
        .iter()
        .enumerate()
        .filter(|(_, id)| order.pinned(**id))
        .map(|(n, _)| n);
    let anchor = pinned.next().unwrap_or(0);
    if direction < 0 {
        return step(ids, current, -1);
    }
    if ids[anchor] != current {
        return Some(anchor);
    }
    Some(pinned.next().unwrap_or((anchor + 1) % ids.len()))
}
pub fn first_mru(
    order: &Order,
    ids: &[usize],
    current: usize,
    recent: &[usize],
    direction: i32,
) -> Option<usize> {
    if ids.is_empty() {
        return None;
    }
    if ids.len() == 1 {
        return Some(0);
    }
    if direction < 0 {
        return step(ids, current, -1);
    }
    let cur = order.leader(current);
    for &raw in recent {
        let cand = order.leader(raw);
        if cand != 0 && cand != cur {
            if let Some(pos) = ids.iter().position(|&id| id == cand) {
                return Some(pos);
            }
        }
    }
    let fallback = first(order, ids, cur, direction)?;
    if cur != 0 && ids[fallback] == cur {
        return Some((fallback + 1) % ids.len());
    }
    Some(fallback)
}
pub fn step(ids: &[usize], cur: usize, delta: i32) -> Option<usize> {
    if ids.is_empty() {
        return None;
    }
    let idx = ids
        .iter()
        .position(|id| *id == cur)
        .map(|i| (i as i32 + delta).rem_euclid(ids.len() as i32) as usize)
        .unwrap_or(if delta < 0 { ids.len() - 1 } else { 0 });
    Some(idx)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn live(ids: &[usize]) -> Vec<(usize, String)> {
        ids.iter().map(|&i| (i, format!("app{}", i % 10))).collect()
    }
    #[test]
    fn prefer_pinned_pair() {
        let mut order = Order::default();
        let ids = [1, 2, 3, 4, 5];
        order.sync(&live(&ids));
        assert_eq!(first(&order, &[], 1, 1), None);
        assert_eq!(first(&order, &ids, 1, -1), Some(4));
        assert_eq!(first(&order, &ids, 1, 1), Some(1));
        assert_eq!(first(&order, &ids, 4, 1), Some(0));
        order.toggle(2);
        order.toggle(4);
        let active = order.active();
        assert_eq!(active, [2, 4, 1, 3, 5]);
        for id in [1, 3, 4, 5, 99] {
            assert_eq!(first(&order, &active, id, 1), Some(0));
        }
        assert_eq!(first(&order, &active, 2, 1), Some(1));
        assert_eq!(step(&active, active[1], 1), Some(2));
        order.sync(&live(&[1, 3, 4, 5]));
        assert_eq!(order.active(), [4, 1, 3, 5]);
        assert_eq!(first(&order, &order.active(), 1, 1), Some(0));
        assert_eq!(first(&order, &order.active(), 4, 1), Some(1));
        order.sync(&live(&[4]));
        assert_eq!(first(&order, &order.active(), 4, 1), Some(0));
    }
    #[test]
    fn first_mru_selects_previous_different_window_and_respects_folders() {
        let mut o = Order::default();
        o.sync(&live(&[1, 2, 3, 4]));
        o.toggle(1);
        o.toggle(2);
        o.toggle(3);
        let ids = o.active();
        assert_eq!(ids, [1, 2, 3, 4]);

        // Ping-pong between slot 0 (id=1) and slot 2 (id=3) without disturbing fixed order.
        assert_eq!(first_mru(&o, &ids, 1, &[1, 3, 2], 1), Some(2));
        assert_eq!(first_mru(&o, &ids, 3, &[3, 1, 2], 1), Some(0));

        // Skips closed windows in MRU history and picks next live different window.
        assert_eq!(first_mru(&o, &ids, 1, &[1, 99, 4, 2], 1), Some(3));

        // Empty MRU falls back cleanly and never picks current when >= 2 windows exist.
        assert_eq!(first_mru(&o, &ids, 1, &[], 1), Some(1));
        assert_eq!(first_mru(&o, &ids, 3, &[], 1), Some(0));

        // Folder members collapse to the same leader so Alt+Tab leaves the folder.
        assert!(o.merge(2, 1));
        let f_ids = o.active();
        assert_eq!(f_ids, [1, 3, 4]);
        assert_eq!(first_mru(&o, &f_ids, 2, &[2, 1, 4], 1), Some(2));
        assert_eq!(first_mru(&o, &f_ids, 2, &[2, 1], 1), Some(1));

        // Reverse direction steps backwards from current.
        assert_eq!(first_mru(&o, &f_ids, 1, &[1, 4], -1), Some(2));
    }

    #[test]
    fn global_mru_mode_browser_wechat_qq_cycle() {
        let mut o = Order::default();
        let (browser, wechat, qq) = (1, 2, 3);
        o.sync(&live(&[browser, wechat, qq]));
        // Browser is pinned while WeChat and QQ are unpinned.
        o.toggle(browser);
        assert_eq!(o.active(), [browser, wechat, qq]);

        // Enable global MRU mode: every switch promotes to index 0 and Alt+Tab defaults to index 1.
        o.ignore_pins = true;
        o.promote_pinned = true;
        let mut recent = vec![browser, wechat, qq];

        // In Browser -> switch to WeChat.
        assert!(o.promote_unpinned(wechat));
        recent.retain(|&v| v != wechat);
        recent.insert(0, wechat);
        let ids = o.active();
        assert_eq!(ids, [wechat, browser, qq]);
        assert_eq!(first_mru(&o, &ids, wechat, &recent, 1), Some(1));
        assert_eq!(ids[1], browser);

        // Press Alt+Tab in WeChat -> switches back to Browser (index 1).
        assert!(o.promote_unpinned(browser));
        recent.retain(|&v| v != browser);
        recent.insert(0, browser);
        let ids = o.active();
        assert_eq!(ids, [browser, wechat, qq]);
        assert_eq!(first_mru(&o, &ids, browser, &recent, 1), Some(1));
        assert_eq!(ids[1], wechat);

        // Switch to QQ -> QQ becomes index 0, Browser index 1, default selects index 1 (Browser).
        assert!(o.promote_unpinned(qq));
        recent.retain(|&v| v != qq);
        recent.insert(0, qq);
        let ids = o.active();
        assert_eq!(ids, [qq, browser, wechat]);
        assert_eq!(first_mru(&o, &ids, qq, &recent, 1), Some(1));
        assert_eq!(ids[1], browser);

        // Disable global MRU mode -> Browser's pinned slot is preserved and returns to front.
        o.ignore_pins = false;
        o.promote_pinned = false;
        o.normalize();
        assert_eq!(o.active(), [browser, qq, wechat]);
        assert!(o.pinned(browser));
    }

    #[test]
    fn first_two_alternate() {
        let mut o = Order::default();
        let ids = [1, 2, 3, 4];
        o.sync(&live(&ids));
        o.toggle(1);
        o.toggle(2);
        let mut cur = 4;
        for expect in [1, 2, 1, 2, 1] {
            cur = ids[first(&o, &ids, cur, 1).unwrap()];
            assert_eq!(cur, expect)
        }
    }
    #[test]
    fn cycle() {
        assert_eq!(step(&[1, 2, 3], 3, 1), Some(0));
        assert_eq!(step(&[1, 2, 3], 1, -1), Some(2));
        assert_eq!(step(&[], 1, 1), None);
    }
    #[test]
    fn reorder() {
        let mut o = Order::default();
        o.sync(&live(&[1, 2, 3, 4]));
        o.drag(3, 1);
        assert_eq!(o.active(), [1, 4, 2, 3]);
        o.drag(0, 3);
        o.sync(&live(&[2, 4, 1, 3]));
        assert_eq!(o.active(), [4, 2, 3, 1]);
    }
    #[test]
    fn keep_pin_during_drag() {
        let mut o = Order::default();
        o.sync(&live(&[1, 2, 3, 4]));
        o.toggle(2);
        assert_eq!(o.active(), [2, 1, 3, 4]);
        // Cross-group drag (pinned -> unpinned or unpinned -> pinned) is ignored.
        o.drag(0, 3);
        assert_eq!(o.active(), [2, 1, 3, 4]);
        o.drag(2, 0);
        assert_eq!(o.active(), [2, 1, 3, 4]);
        // Drag within unpinned group works.
        o.drag(1, 3);
        assert_eq!(o.active(), [2, 3, 4, 1]);
        assert!(o.pinned(2));
    }
    #[test]
    fn reserve() {
        let mut o = Order::default();
        o.sync(&live(&[1, 2, 3]));
        o.toggle(2);
        o.sync(&live(&[3, 1]));
        assert_eq!(o.active(), [1, 3]);
        o.drag(1, 0);
        o.sync(&live(&[12, 1, 3]));
        assert_eq!(o.active(), [12, 3, 1]);
        assert!(o.pinned(12));
        o.toggle(12);
        o.sync(&live(&[3, 1]));
        assert_eq!(o.slots.len(), 2);
    }
    #[test]
    fn pin_appends_to_pinned_group_and_unpin_moves_to_unpinned_front() {
        let mut o = Order::default();
        o.sync(&live(&[1, 2, 3, 4, 5]));
        assert!(o.toggle(3));
        assert_eq!(o.active(), [3, 1, 2, 4, 5]);
        assert!(o.toggle(5));
        assert_eq!(o.active(), [3, 5, 1, 2, 4]);
        assert!(o.toggle(1));
        assert_eq!(o.active(), [3, 5, 1, 2, 4]);
        // Unpin 3 -> moves to front of unpinned group, keeping [5, 1] pinned in order.
        assert!(o.toggle(3));
        assert_eq!(o.active(), [5, 1, 3, 2, 4]);
        assert!(!o.pinned(3));
        assert!(o.pinned(5));
        assert!(o.pinned(1));
    }
    #[test]
    fn promote_unpinned_moves_to_front_of_unpinned_only() {
        let mut o = Order::default();
        o.sync(&live(&[1, 2, 3, 4, 5]));
        o.toggle(2);
        o.toggle(4);
        assert_eq!(o.active(), [2, 4, 1, 3, 5]);
        // Switching to unpinned 5 moves it right after pinned [2, 4].
        assert!(o.promote_unpinned(5));
        assert_eq!(o.active(), [2, 4, 5, 1, 3]);
        // Already at front of unpinned -> no change.
        assert!(!o.promote_unpinned(5));
        // Switching to pinned 4 does not change order by default.
        assert!(!o.promote_unpinned(4));
        assert_eq!(o.active(), [2, 4, 5, 1, 3]);
    }
    #[test]
    fn promote_pinned_reorders_pinned_zone_only_when_enabled() {
        let mut o = Order::default();
        o.sync(&live(&[1, 2, 3, 4, 5]));
        o.toggle(2);
        o.toggle(4);
        assert_eq!(o.active(), [2, 4, 1, 3, 5]);
        // Disabled by default: pinned windows stay fixed.
        assert!(!o.promote_unpinned(4));
        assert_eq!(o.active(), [2, 4, 1, 3, 5]);
        // Enabled: pinned windows reorder among themselves by recency.
        o.promote_pinned = true;
        assert!(o.promote_unpinned(4));
        assert_eq!(o.active(), [4, 2, 1, 3, 5]);
        assert!(!o.promote_unpinned(4));
        // Unpinned windows remain strictly behind the pinned zone.
        assert!(o.promote_unpinned(5));
        assert_eq!(o.active(), [4, 2, 5, 1, 3]);
        // Pinned folder moves together to the front of the pinned zone.
        assert!(o.merge(1, 3));
        assert!(o.toggle(3));
        assert_eq!(o.active(), [4, 2, 3, 5]);
        assert!(o.promote_unpinned(1));
        assert_eq!(o.active(), [3, 4, 2, 5]);
        assert_eq!(o.members(3), [3, 1]);
        // Disabling again locks pinned order immediately.
        o.promote_pinned = false;
        assert!(!o.promote_unpinned(2));
        assert_eq!(o.active(), [3, 4, 2, 5]);
    }
    #[test]
    fn remove_live_closes_window_and_preserves_pinned_slot() {
        let mut o = Order::default();
        o.sync(&live(&[1, 2, 3]));
        o.toggle(2);
        assert_eq!(o.active(), [2, 1, 3]);
        assert!(o.remove_live(3));
        assert_eq!(o.active(), [2, 1]);
        assert_eq!(o.slots.len(), 2);
        assert!(o.remove_live(2));
        assert_eq!(o.active(), [1]);
        assert_eq!(o.slots.len(), 2);
        assert!(o.slots[0].pin && o.slots[0].id == 0);
    }
    #[test]
    fn twins() {
        let mut o = Order::default();
        o.sync(&live(&[1, 11, 2]));
        o.sync(&live(&[11, 21, 2]));
        assert_eq!(o.active(), [21, 11, 2]);
    }
    #[test]
    fn folder_lifecycle_and_drag() {
        let mut o = Order::default();
        o.sync(&live(&[1, 2, 3, 4, 5]));
        assert!(!o.merge(1, 1));
        assert!(o.merge(1, 3));
        let n = o.folder(3);
        assert_eq!(o.active(), [2, 3, 4, 5]);
        assert_eq!(o.members(1), [3, 1]);
        assert!(o.join(5, n));
        assert!(!o.merge(1, 4));
        assert!(!o.join(1, n));
        o.drag(1, 2);
        assert_eq!(o.active(), [2, 4, 3]);
        assert_eq!(o.members(5), [3, 1, 5]);
        o.toggle(3);
        assert_eq!(o.active(), [3, 2, 4]);
        assert_eq!(first(&o, &o.active(), o.leader(5), 1), Some(1));
        o.expand = true;
        assert_eq!(o.active(), [3, 1, 5, 2, 4]);
        assert_eq!(o.members(1), [1]);
        o.expand = false;
        assert!(o.remove_member(1, n));
        assert_eq!(o.members(3), [3, 5]);
        assert_eq!(o.active(), [3, 1, 2, 4]);
        assert!(o.dissolve(n));
        assert_eq!(o.active(), [3, 1, 5, 2, 4]);
        assert!(o.names.is_empty());
    }
    #[test]
    fn folder_siblings_and_reopen() {
        let p =
            std::env::temp_dir().join(format!("windowloop-folders-{}.order", std::process::id()));
        let mut o = Order::default();
        o.sync(&live(&[1, 11, 2]));
        o.toggle(2);
        assert!(o.merge(11, 2));
        let n = o.folder(2);
        o.names.insert(n, "工作 资料".into());
        o.save(&p).unwrap();
        let mut b = Order::load(&p);
        std::fs::remove_file(&p).unwrap();
        b.sync(&live(&[11, 1, 2]));
        assert_eq!(b.names[&n], "工作 资料");
        assert_eq!(b.members(11), [2, 11]);
        assert_eq!(b.folder(1), 0);
        b.sync(&live(&[1]));
        assert_eq!(b.active(), [1]);
        b.sync(&live(&[1, 21, 12]));
        assert_eq!(b.members(12), [12, 21]);
        assert!(b.pinned(12));
        b.ignore_pins = true;
        assert!(!b.pinned(12));
        b.ignore_pins = false;
        assert!(b.pinned(12));
    }
    #[test]
    fn save() {
        let p = std::env::temp_dir().join(format!("windowloop-{}.txt", std::process::id()));
        let mut o = Order::default();
        o.sync(&[(1, "中文 程序".into()), (2, "app".into())]);
        o.save(&p).unwrap();
        o.toggle(1);
        o.save(&p).unwrap();
        let mut b = Order::load(&p);
        b.sync(&[(4, "app".into()), (3, "中文 程序".into())]);
        assert_eq!(b.active(), [3, 4]);
        assert!(b.pinned(3));
        let _ = fs::remove_file(p);
    }
}
