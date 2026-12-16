use std::{fs, io, path::Path};
#[derive(Default, Clone, Debug, PartialEq)]
pub struct Slot {
    pub key: String,
    pub id: usize,
    pub pin: bool,
}
#[derive(Default)]
pub struct Order {
    pub slots: Vec<Slot>,
}
impl Order {
    pub fn load(p: &Path) -> Self {
        let mut slots = Vec::new();
        if let Ok(data) = fs::read_to_string(p) {
            for line in data.lines().take(4096) {
                if let Some((v, k)) = line.split_once('\t') {
                    if (v == "+" || v == "-") && !k.is_empty() {
                        slots.push(Slot {
                            key: k.into(),
                            id: 0,
                            pin: v == "+",
                        });
                    }
                }
            }
        }
        let mut order = Self { slots };
        order.normalize();
        order
    }
    pub fn save(&self, p: &Path) -> io::Result<()> {
        let mut out = String::new();
        for s in &self.slots {
            out.push_str(if s.pin { "+\t" } else { "-\t" });
            out.push_str(&s.key);
            out.push('\n');
        }
        let tmp = p.with_extension("order.tmp");
        fs::write(&tmp, out)?;
        fs::rename(tmp, p)
    }
    fn normalize(&mut self) {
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
        self.slots.iter().take_while(|s| s.pin).count()
    }
    // First match still-live handles, then use free slots for restarted applications.
    pub fn sync(&mut self, live: &[(usize, String)]) {
        for s in &mut self.slots {
            if !live.iter().any(|(id, key)| s.id == *id && *key == s.key) {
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
                });
            }
        }
        self.slots.retain(|s| s.pin || s.id != 0);
        self.normalize();
    }
    pub fn active(&self) -> Vec<usize> {
        self.slots
            .iter()
            .filter(|s| s.id != 0)
            .map(|s| s.id)
            .collect()
    }
    pub fn pinned(&self, id: usize) -> bool {
        self.slots.iter().any(|s| s.id == id && s.pin)
    }
    pub fn toggle(&mut self, id: usize) -> bool {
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
        let before: Vec<usize> = self.active();
        self.normalize();
        let Some(idx) = self.slots.iter().position(|s| s.id == id) else {
            return self.active() != before;
        };
        if self.slots[idx].pin {
            return self.active() != before;
        }
        let target = self.pin_end();
        if idx == target {
            return self.active() != before;
        }
        let slot = self.slots.remove(idx);
        self.slots.insert(target, slot);
        true
    }
    pub fn remove_live(&mut self, id: usize) -> bool {
        let Some(idx) = self.slots.iter().position(|s| s.id == id) else {
            return false;
        };
        if self.slots[idx].pin {
            self.slots[idx].id = 0;
        } else {
            self.slots.remove(idx);
        }
        true
    }
    pub fn drag(&mut self, from: usize, to: usize) {
        let pos: Vec<_> = self
            .slots
            .iter()
            .enumerate()
            .filter_map(|(i, s)| (s.id != 0).then_some(i))
            .collect();
        if from >= pos.len() || to >= pos.len() || from == to {
            return;
        }
        let from_pin = self.slots[pos[from]].pin;
        if self.slots[pos[to]].pin != from_pin {
            return;
        }
        let mut prev = pos[from];
        for offset in 1..=from.abs_diff(to) {
            let next = pos[if from < to {
                from + offset
            } else {
                from - offset
            }];
            if self.slots[next].pin == from_pin {
                self.slots.swap(prev, next);
                prev = next;
            }
        }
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
        // Switching to pinned 4 does not change order.
        assert!(!o.promote_unpinned(4));
        assert_eq!(o.active(), [2, 4, 5, 1, 3]);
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
