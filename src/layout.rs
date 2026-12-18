use std::{fs, io, path::Path};
pub const SIZES: &[i32] = &[75, 90, 100, 115, 130, 150];
pub const LAYOUTS: &[(&str, &str)] = &[
    ("auto", "自动网格"),
    ("row", "横向单排"),
    ("column", "纵向单列"),
    ("two", "每行 2 个"),
    ("three", "每行 3 个"),
    ("four", "每行 4 个"),
    ("five", "每行 5 个"),
];
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Preferences {
    pub size: usize,
    pub layout: usize,
}
impl Default for Preferences {
    fn default() -> Self {
        Self { size: 2, layout: 0 }
    }
}
impl Preferences {
    pub fn load(path: &Path) -> Self {
        let mut p = Self::default();
        for line in fs::read_to_string(path).unwrap_or_default().lines() {
            if let Some((key, value)) = line.split_once('=') {
                match key.trim() {
                    "size" => {
                        if let Some(i) = SIZES
                            .iter()
                            .position(|v| Some(*v) == value.trim().parse::<i32>().ok())
                        {
                            p.size = i
                        }
                    }
                    "layout" => {
                        if let Some(i) = LAYOUTS.iter().position(|v| v.0 == value.trim()) {
                            p.layout = i
                        }
                    }
                    _ => {}
                }
            }
        }
        p
    }
    #[cfg(test)]
    pub fn save(self, path: &Path) -> io::Result<()> {
        self.save_with(path, "")
    }
    pub fn save_with(self, path: &Path, features: &str) -> io::Result<()> {
        let temp = path.with_extension("ini.tmp");
        fs::write(
            &temp,
            format!(
                "[panel]\r\nsize={}\r\nlayout={}\r\n{features}",
                SIZES[self.size], LAYOUTS[self.layout].0
            ),
        )?;
        fs::rename(temp, path)
    }
    pub fn grid(self, n: i32, sw: i32, sh: i32, dpi: u32) -> (f32, i32, i32) {
        let size = SIZES[self.size] as f32 / 100.;
        let count = n.max(1);
        let scale = (dpi.max(48) as f32 / 96. * size)
            .min(sw as f32 / 320.)
            .min(sh as f32 / 320.)
            .max(0.1);
        let across = (((sw as f32 / scale) as i32 - 72) / 248).max(1);
        let down = (((sh as f32 / scale) as i32 - 140) / 180).max(1);
        let (limit, rows) = match self.layout {
            0 => (across.min(5), down.min(3)),
            1 => (across, 1),
            2 => (1, down),
            fixed => (across.min(fixed as i32 - 1), down),
        };
        let mut cols = limit.min(count);
        if self.layout == 0 && count > cols && count < cols * 2 && rows > 1 {
            cols = (count + 1) / 2
        }
        let rows = ((count + cols - 1) / cols).min(rows);
        (scale, cols, rows)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip() {
        let path =
            std::env::temp_dir().join(format!("WindowLoop-settings-{}.ini", std::process::id()));
        for layout in 0..LAYOUTS.len() {
            for size in 0..SIZES.len() {
                let p = Preferences { layout, size };
                p.save(&path).unwrap();
                assert_eq!(Preferences::load(&path), p);
            }
        }
        fs::write(&path, "size=999\nlayout=unknown").unwrap();
        assert_eq!(Preferences::load(&path), Preferences::default());
        fs::remove_file(&path).unwrap();
    }
    #[test]
    fn fits() {
        for layout in 0..LAYOUTS.len() {
            for size in 0..SIZES.len() {
                for (sw, sh, dpi) in [
                    (800, 550, 96),
                    (1080, 1920, 144),
                    (1366, 728, 120),
                    (1920, 1040, 96),
                    (3840, 2020, 192),
                ] {
                    for n in 1..60 {
                        let (scale, c, r) = Preferences { size, layout }.grid(n, sw, sh, dpi);
                        assert!(c >= 1 && r >= 1 && c <= n);
                        assert!((c * 248 + 28) as f32 * scale <= sw as f32);
                        assert!((r * 180 + 94) as f32 * scale <= sh as f32);
                        if layout == 1 {
                            assert_eq!(r, 1)
                        }
                        if layout == 2 {
                            assert_eq!(c, 1)
                        }
                        if layout >= 3 {
                            assert!(c <= layout as i32 - 1)
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn desired_columns() {
        assert_eq!(Preferences::default().grid(6, 1920, 1040, 96), (1., 3, 2));
        for (index, cols) in [(1, 7), (2, 1), (3, 2), (4, 3), (5, 4), (6, 5)] {
            assert_eq!(
                Preferences {
                    layout: index,
                    size: 2
                }
                .grid(10, 1920, 1040, 96)
                .1,
                cols
            );
        }
    }
}
