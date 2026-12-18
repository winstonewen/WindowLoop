pub fn grid(n: i32, sw: i32, sh: i32, dpi: u32) -> (f32, i32, i32) {
    let count = n.max(1);
    let base = dpi.max(48) as f32 / 96.;
    let fit = |factor: f32, max_rows: i32| {
        let scale = (base * factor)
            .min(sw as f32 / 320.)
            .min(sh as f32 / 320.)
            .max(0.1);
        let across = (((sw as f32 / scale) as i32 - 72) / 248).clamp(1, 7);
        let down = (((sh as f32 / scale) as i32 - 140) / 180).max(1);
        let cols = across.min(count);
        let rows = ((count + cols - 1) / cols).min(down.min(max_rows));
        (scale, cols, rows, cols * rows >= count)
    };
    for &(factor, max_rows) in &[(1.30, 2), (1.15, 3), (1.00, i32::MAX), (0.85, i32::MAX)] {
        let (scale, cols, rows, all_fit) = fit(factor, max_rows);
        if all_fit {
            return (scale, cols, rows);
        }
    }
    let (scale, cols, rows, _) = fit(0.85, i32::MAX);
    (scale, cols, rows)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fits() {
        for (sw, sh, dpi) in [
            (800, 550, 96),
            (1080, 1920, 144),
            (1366, 728, 120),
            (1920, 1040, 96),
            (2560, 1400, 120),
            (3840, 2020, 192),
        ] {
            for n in 1..60 {
                let (scale, c, r) = grid(n, sw, sh, dpi);
                assert!(c >= 1 && r >= 1 && c <= n);
                assert!((c * 248 + 28) as f32 * scale <= sw as f32);
                assert!((r * 180 + 94) as f32 * scale <= sh as f32);
            }
        }
    }
    #[test]
    fn adaptive_scale_shrinks_as_windows_grow() {
        assert_eq!(grid(4, 1920, 1040, 96), (1.30, 4, 1));
        assert_eq!(grid(8, 1920, 1040, 96), (1.30, 5, 2));
        assert_eq!(grid(15, 1920, 1040, 96), (1.15, 6, 3));
        assert_eq!(grid(24, 1920, 1040, 96), (1.00, 7, 4));
        assert_eq!(grid(36, 1920, 1040, 96), (0.85, 7, 6));
    }
}
