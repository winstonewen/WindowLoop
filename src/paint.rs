use super::*;

#[derive(Clone, Copy)]
struct Rgba(u8, u8, u8, u8);

#[inline]
fn premul(r: u8, g: u8, b: u8, a: u8) -> u32 {
    let a32 = a as u32;
    let rp = (r as u32 * a32 + 127) / 255;
    let gp = (g as u32 * a32 + 127) / 255;
    let bp = (b as u32 * a32 + 127) / 255;
    (a32 << 24) | (rp << 16) | (gp << 8) | bp
}

#[inline]
fn blend_over(dst: u32, r: u8, g: u8, b: u8, a: u8) -> u32 {
    if a == 0 {
        return dst;
    }
    if a == 255 {
        return (255u32 << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
    }
    let sa = a as u32;
    let inv = 255 - sa;
    let sr = (r as u32 * sa + 127) / 255;
    let sg = (g as u32 * sa + 127) / 255;
    let sb = (b as u32 * sa + 127) / 255;

    let da = (dst >> 24) & 255;
    let dr = (dst >> 16) & 255;
    let dg = (dst >> 8) & 255;
    let db = dst & 255;

    let oa = sa + (da * inv + 127) / 255;
    let or = (sr + (dr * inv + 127) / 255).min(255);
    let og = (sg + (dg * inv + 127) / 255).min(255);
    let ob = (sb + (db * inv + 127) / 255).min(255);
    (oa.min(255) << 24) | (or << 16) | (og << 8) | ob
}

#[inline]
fn lerp_u8(a: u8, b: u8, t: f32) -> u8 {
    (a as f32 + (b as f32 - a as f32) * t)
        .clamp(0.0, 255.0)
        .round() as u8
}

#[inline]
fn lerp_rgba(a: Rgba, b: Rgba, t: f32) -> Rgba {
    Rgba(
        lerp_u8(a.0, b.0, t),
        lerp_u8(a.1, b.1, t),
        lerp_u8(a.2, b.2, t),
        lerp_u8(a.3, b.3, t),
    )
}

#[inline]
fn sdf_round_rect(px: f32, py: f32, cx: f32, cy: f32, hx: f32, hy: f32, r: f32) -> f32 {
    let qx = (px - cx).abs() - (hx - r);
    let qy = (py - cy).abs() - (hy - r);
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
}

#[inline]
fn dist_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let vx = bx - ax;
    let vy = by - ay;
    let wx = px - ax;
    let wy = py - ay;
    let len2 = vx * vx + vy * vy;
    let t = if len2 > 0.0 {
        ((wx * vx + wy * vy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let dx = wx - vx * t;
    let dy = wy - vy * t;
    (dx * dx + dy * dy).sqrt()
}

struct Canvas {
    dc: HDC,
    scale: f32,
    ptr: *mut u32,
    width: i32,
    height: i32,
}

fn box_blur_h(src: &[u32], dst: &mut [u32], w: usize, h: usize, r: usize) {
    let win = (2 * r + 1) as u32;
    let half = win / 2;
    for y in 0..h {
        let row = y * w;
        let first = src[row];
        let mut sr = ((first >> 16) & 255) * (r as u32 + 1);
        let mut sg = ((first >> 8) & 255) * (r as u32 + 1);
        let mut sb = (first & 255) * (r as u32 + 1);
        for k in 1..=r {
            let p = src[row + k.min(w - 1)];
            sr += (p >> 16) & 255;
            sg += (p >> 8) & 255;
            sb += p & 255;
        }
        for x in 0..w {
            let or = (sr + half) / win;
            let og = (sg + half) / win;
            let ob = (sb + half) / win;
            dst[row + x] = 0xFF00_0000 | (or << 16) | (og << 8) | ob;
            let add_idx = (x + r + 1).min(w - 1);
            let sub_idx = x.saturating_sub(r);
            let pa = src[row + add_idx];
            let ps = src[row + sub_idx];
            sr = sr + ((pa >> 16) & 255) - ((ps >> 16) & 255);
            sg = sg + ((pa >> 8) & 255) - ((ps >> 8) & 255);
            sb = sb + (pa & 255) - (ps & 255);
        }
    }
}

fn box_blur_v(src: &[u32], dst: &mut [u32], w: usize, h: usize, r: usize) {
    let win = (2 * r + 1) as u32;
    let half = win / 2;
    for x in 0..w {
        let first = src[x];
        let mut sr = ((first >> 16) & 255) * (r as u32 + 1);
        let mut sg = ((first >> 8) & 255) * (r as u32 + 1);
        let mut sb = (first & 255) * (r as u32 + 1);
        for k in 1..=r {
            let p = src[k.min(h - 1) * w + x];
            sr += (p >> 16) & 255;
            sg += (p >> 8) & 255;
            sb += p & 255;
        }
        for y in 0..h {
            let or = (sr + half) / win;
            let og = (sg + half) / win;
            let ob = (sb + half) / win;
            dst[y * w + x] = 0xFF00_0000 | (or << 16) | (og << 8) | ob;
            let add_y = (y + r + 1).min(h - 1);
            let sub_y = y.saturating_sub(r);
            let pa = src[add_y * w + x];
            let ps = src[sub_y * w + x];
            sr = sr + ((pa >> 16) & 255) - ((ps >> 16) & 255);
            sg = sg + ((pa >> 8) & 255) - ((ps >> 8) & 255);
            sb = sb + (pa & 255) - (ps & 255);
        }
    }
}

pub fn box_blur_3pass(pixels: &mut [u32], w: usize, h: usize, radius: usize) {
    if w == 0 || h == 0 || radius == 0 || pixels.len() != w * h {
        return;
    }
    let r = radius.min(w.max(h));
    let mut tmp = vec![0u32; w * h];
    for _ in 0..3 {
        box_blur_h(pixels, &mut tmp, w, h, r);
        box_blur_v(&tmp, pixels, w, h, r);
    }
}

// Source-over for two premultiplied BGRA pixels. The paired channels
// fit in 16 bits through the rounded division by 255.
#[inline]
fn composite(dst: u32, src: u32) -> u32 {
    const MASK: u32 = 0x00ff00ff;
    let inv = 255 - (src >> 24);
    let attenuate = |v: u32| {
        let x = (v & MASK) * inv + 0x00800080;
        ((x + ((x >> 8) & MASK)) >> 8) & MASK
    };
    src + (attenuate(dst) | (attenuate(dst >> 8) << 8))
}

fn sample_step(scale: f32) -> i32 {
    (14.0 * scale).round().clamp(6.0, 28.0) as i32 / 4
}

// Interpolate premultiplied pixels, two channels per multiplication.
#[inline]
fn mix_pixels(a: u32, b: u32, t: u32) -> u32 {
    const MASK: u32 = 0x00ff00ff;
    let pair =
        |a: u32, b: u32| (((a & MASK) * (256 - t) + (b & MASK) * t + 0x00800080) >> 8) & MASK;
    pair(a, b) | (pair(a >> 8, b >> 8) << 8)
}

fn expand_glass(src: &[u32], dst: &mut [u32], width: usize, step: usize) {
    let sw = width.div_ceil(step);
    let sh = src.len() / sw;
    let mut rows = [vec![0; width], vec![0; width]];
    let mut next = 0;
    for (y, line) in dst.chunks_exact_mut(width).enumerate() {
        let sy = y / step;
        let below = (sy + 1).min(sh - 1);
        while next <= below {
            let row = &src[next * sw..(next + 1) * sw];
            for (x, px) in rows[next % 2].iter_mut().enumerate() {
                let sx = x / step;
                *px = mix_pixels(
                    row[sx],
                    row[(sx + 1).min(sw - 1)],
                    (x % step * 256 / step) as u32,
                );
            }
            next += 1;
        }
        let t = (y % step * 256 / step) as u32;
        for ((p, &a), &b) in line.iter_mut().zip(&rows[sy % 2]).zip(&rows[below % 2]) {
            *p = mix_pixels(a, b, t);
        }
    }
}

// The blur removes fine detail. Sample a small surface before doing the six
// blur passes, then interpolate the tinted result under full-resolution UI.
pub unsafe fn capture_blurred_backdrop(x: i32, y: i32, w: i32, h: i32, scale: f32) -> Vec<u32> {
    if w <= 0 || h <= 0 {
        return Vec::new();
    }
    let screen = GetDC(null_mut());
    if screen.is_null() {
        return Vec::new();
    }
    let step = sample_step(scale);
    let sw = (w + step - 1) / step;
    let sh = (h + step - 1) / step;
    let (c, bmp, old) = canvas(screen, sw, sh, scale / step as f32);
    let mut out = Vec::new();
    if !c.ptr.is_null() {
        SetStretchBltMode(c.dc, HALFTONE);
        SetBrushOrgEx(c.dc, 0, 0, null_mut());
        let ok = StretchBlt(c.dc, 0, 0, sw, sh, screen, x, y, w, h, SRCCOPY) != 0;
        GdiFlush();
        if ok {
            out = c.buf_mut().to_vec();
            let radius = (14.0 * scale).round().clamp(6.0, 28.0) / step as f32;
            box_blur_3pass(&mut out, sw as usize, sh as usize, radius.round() as usize);
        }
    }
    SelectObject(c.dc, old);
    DeleteObject(bmp);
    DeleteDC(c.dc);
    ReleaseDC(null_mut(), screen);
    out
}

impl Canvas {
    fn p(&self, x: i32) -> i32 {
        (x as f32 * self.scale).round() as i32
    }
    fn pf(&self, x: f32) -> f32 {
        x * self.scale
    }
    unsafe fn buf_mut(&self) -> &mut [u32] {
        std::slice::from_raw_parts_mut(self.ptr, (self.width * self.height) as usize)
    }
    unsafe fn fill_round_grad(&self, x: f32, y: f32, w: f32, h: f32, r: f32, top: Rgba, bot: Rgba) {
        let (lx, ly, lw, lh) = (self.pf(x), self.pf(y), self.pf(w), self.pf(h));
        let rr = self.pf(r).min(lw * 0.5).min(lh * 0.5).max(0.0);
        let cx = lx + lw * 0.5;
        let cy = ly + lh * 0.5;
        let hx = lw * 0.5;
        let hy = lh * 0.5;

        let x0 = (lx.floor() as i32 - 1).max(0);
        let y0 = (ly.floor() as i32 - 1).max(0);
        let x1 = ((lx + lw).ceil() as i32 + 1).min(self.width);
        let y1 = ((ly + lh).ceil() as i32 + 1).min(self.height);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let stride = self.width as usize;
        let buf = self.buf_mut();
        let inner_y0 = ((ly + rr + 1.5).ceil() as i32).clamp(y0, y1);
        let inner_y1 = ((ly + lh - rr - 1.5).floor() as i32).clamp(inner_y0, y1);
        let inner_x0 = ((lx + rr + 1.5).ceil() as i32).clamp(x0, x1);
        let inner_x1 = ((lx + lw - rr - 1.5).floor() as i32).clamp(inner_x0, x1);
        for py in y0..y1 {
            let fy = py as f32 + 0.5;
            let t = ((fy - ly) / lh.max(1.0)).clamp(0.0, 1.0);
            let col = lerp_rgba(top, bot, t);
            if col.3 == 0 {
                continue;
            }
            let row = py as usize * stride;
            if py >= inner_y0 && py < inner_y1 && inner_x0 < inner_x1 {
                for px in x0..inner_x0 {
                    let fx = px as f32 + 0.5;
                    let d = sdf_round_rect(fx, fy, cx, cy, hx, hy, rr);
                    let cov = (0.5 - d).clamp(0.0, 1.0);
                    if cov > 0.0 {
                        let a = (col.3 as f32 * cov).round() as u8;
                        if a > 0 {
                            buf[row + px as usize] =
                                blend_over(buf[row + px as usize], col.0, col.1, col.2, a);
                        }
                    }
                }
                for px in inner_x0..inner_x1 {
                    buf[row + px as usize] =
                        blend_over(buf[row + px as usize], col.0, col.1, col.2, col.3);
                }
                for px in inner_x1..x1 {
                    let fx = px as f32 + 0.5;
                    let d = sdf_round_rect(fx, fy, cx, cy, hx, hy, rr);
                    let cov = (0.5 - d).clamp(0.0, 1.0);
                    if cov > 0.0 {
                        let a = (col.3 as f32 * cov).round() as u8;
                        if a > 0 {
                            buf[row + px as usize] =
                                blend_over(buf[row + px as usize], col.0, col.1, col.2, a);
                        }
                    }
                }
            } else {
                for px in x0..x1 {
                    let fx = px as f32 + 0.5;
                    let d = sdf_round_rect(fx, fy, cx, cy, hx, hy, rr);
                    let cov = (0.5 - d).clamp(0.0, 1.0);
                    if cov > 0.0 {
                        let a = (col.3 as f32 * cov).round() as u8;
                        if a > 0 {
                            buf[row + px as usize] =
                                blend_over(buf[row + px as usize], col.0, col.1, col.2, a);
                        }
                    }
                }
            }
        }
    }
    unsafe fn stroke_round_grad(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        thickness: f32,
        top: Rgba,
        bot: Rgba,
    ) {
        let (lx, ly, lw, lh) = (self.pf(x), self.pf(y), self.pf(w), self.pf(h));
        let rr = self.pf(r).min(lw * 0.5).min(lh * 0.5).max(0.0);
        let th = (thickness * self.scale).max(1.0);
        let half_th = th * 0.5;
        let cx = lx + lw * 0.5;
        let cy = ly + lh * 0.5;
        let hx = lw * 0.5 - half_th;
        let hy = lh * 0.5 - half_th;
        let ir = (rr - half_th).max(0.0);

        let x0 = (lx.floor() as i32 - 1).max(0);
        let y0 = (ly.floor() as i32 - 1).max(0);
        let x1 = ((lx + lw).ceil() as i32 + 1).min(self.width);
        let y1 = ((ly + lh).ceil() as i32 + 1).min(self.height);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let stride = self.width as usize;
        let buf = self.buf_mut();
        let skip_y0 = ((ly + rr.max(th) + 2.0).ceil() as i32).clamp(y0, y1);
        let skip_y1 = ((ly + lh - rr.max(th) - 2.0).floor() as i32).clamp(skip_y0, y1);
        let skip_x0 = ((lx + th + 2.0).ceil() as i32).clamp(x0, x1);
        let skip_x1 = ((lx + lw - th - 2.0).floor() as i32).clamp(skip_x0, x1);
        for py in y0..y1 {
            let fy = py as f32 + 0.5;
            let t = ((fy - ly) / lh.max(1.0)).clamp(0.0, 1.0);
            let col = lerp_rgba(top, bot, t);
            if col.3 == 0 {
                continue;
            }
            let row = py as usize * stride;
            if py >= skip_y0 && py < skip_y1 && skip_x0 < skip_x1 {
                for px in x0..skip_x0 {
                    let fx = px as f32 + 0.5;
                    let d = sdf_round_rect(fx, fy, cx, cy, hx, hy, ir).abs() - half_th;
                    let cov = (0.5 - d).clamp(0.0, 1.0);
                    if cov > 0.0 {
                        let a = (col.3 as f32 * cov).round() as u8;
                        if a > 0 {
                            buf[row + px as usize] =
                                blend_over(buf[row + px as usize], col.0, col.1, col.2, a);
                        }
                    }
                }
                for px in skip_x1..x1 {
                    let fx = px as f32 + 0.5;
                    let d = sdf_round_rect(fx, fy, cx, cy, hx, hy, ir).abs() - half_th;
                    let cov = (0.5 - d).clamp(0.0, 1.0);
                    if cov > 0.0 {
                        let a = (col.3 as f32 * cov).round() as u8;
                        if a > 0 {
                            buf[row + px as usize] =
                                blend_over(buf[row + px as usize], col.0, col.1, col.2, a);
                        }
                    }
                }
            } else {
                for px in x0..x1 {
                    let fx = px as f32 + 0.5;
                    let d = sdf_round_rect(fx, fy, cx, cy, hx, hy, ir).abs() - half_th;
                    let cov = (0.5 - d).clamp(0.0, 1.0);
                    if cov > 0.0 {
                        let a = (col.3 as f32 * cov).round() as u8;
                        if a > 0 {
                            buf[row + px as usize] =
                                blend_over(buf[row + px as usize], col.0, col.1, col.2, a);
                        }
                    }
                }
            }
        }
    }
    unsafe fn line_aa(&self, ax: f32, ay: f32, bx: f32, by: f32, thickness: f32, col: Rgba) {
        let (ax, ay, bx, by) = (self.pf(ax), self.pf(ay), self.pf(bx), self.pf(by));
        let half_th = (thickness * self.scale).max(1.0) * 0.5;
        let pad = half_th + 1.5;
        let x0 = (ax.min(bx) - pad).floor().max(0.0) as i32;
        let y0 = (ay.min(by) - pad).floor().max(0.0) as i32;
        let x1 = (ax.max(bx) + pad).ceil().min(self.width as f32) as i32;
        let y1 = (ay.max(by) + pad).ceil().min(self.height as f32) as i32;
        let stride = self.width as usize;
        let buf = self.buf_mut();
        for py in y0..y1 {
            let fy = py as f32 + 0.5;
            let row = py as usize * stride;
            for px in x0..x1 {
                let fx = px as f32 + 0.5;
                let d = dist_segment(fx, fy, ax, ay, bx, by) - half_th;
                let cov = (0.5 - d).clamp(0.0, 1.0);
                if cov > 0.0 {
                    let a = (col.3 as f32 * cov).round() as u8;
                    if a > 0 {
                        buf[row + px as usize] =
                            blend_over(buf[row + px as usize], col.0, col.1, col.2, a);
                    }
                }
            }
        }
    }
    unsafe fn text(
        &self,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        txt: &str,
        size: i32,
        bold: bool,
        rgb: u32,
        align: u32,
    ) {
        let (px, py, pw, ph) = (self.p(x), self.p(y), self.p(width), self.p(height));
        if pw <= 0 || ph <= 0 {
            return;
        }
        let (sc, bmp, old) = canvas(self.dc, pw, ph, self.scale);
        if sc.ptr.is_null() {
            SelectObject(sc.dc, old);
            DeleteObject(bmp);
            DeleteDC(sc.dc);
            return;
        }
        let sbuf = std::slice::from_raw_parts_mut(sc.ptr, (pw * ph) as usize);
        sbuf.fill(0);

        let family = if txt.is_ascii() {
            "Segoe UI"
        } else {
            "Microsoft YaHei UI"
        };
        let f = CreateFontW(
            -self.p(size),
            0,
            0,
            0,
            if bold { 600 } else { 400 },
            0,
            0,
            0,
            1,
            0,
            0,
            4, // ANTIALIASED_QUALITY (grayscale AA for clean alpha extraction)
            0,
            w(family).as_ptr(),
        );
        let old_f = SelectObject(sc.dc, f);
        SetTextColor(sc.dc, 0x00ffffff);
        SetBkMode(sc.dc, TRANSPARENT as i32);
        let mut bounds = RECT {
            left: 0,
            top: 0,
            right: pw,
            bottom: ph,
        };
        DrawTextW(
            sc.dc,
            w(txt).as_ptr(),
            -1,
            &mut bounds,
            DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX | DT_VCENTER | align,
        );
        GdiFlush();
        SelectObject(sc.dc, old_f);
        DeleteObject(f);

        let tr = ((rgb >> 16) & 255) as u8;
        let tg = ((rgb >> 8) & 255) as u8;
        let tb = (rgb & 255) as u8;
        let dst = self.buf_mut();
        let stride = self.width as usize;
        for sy in 0..ph {
            let dy = py + sy;
            if dy < 0 || dy >= self.height {
                continue;
            }
            let drow = dy as usize * stride;
            let srow = sy as usize * pw as usize;
            for sx in 0..pw {
                let dx = px + sx;
                if dx < 0 || dx >= self.width {
                    continue;
                }
                let sp = sbuf[srow + sx as usize];
                let cov = (((sp >> 16) & 255).max((sp >> 8) & 255).max(sp & 255)) as u8;
                if cov > 0 {
                    dst[drow + dx as usize] = blend_over(dst[drow + dx as usize], tr, tg, tb, cov);
                }
            }
        }
        SelectObject(sc.dc, old);
        DeleteObject(bmp);
        DeleteDC(sc.dc);
    }
    unsafe fn draw_icon(&self, x: i32, y: i32, size: i32, icon: usize) -> bool {
        if icon == 0 {
            return false;
        }
        let (px, py, ps) = (self.p(x), self.p(y), self.p(size));
        if ps <= 0 {
            return false;
        }
        let x0 = px.max(0);
        let y0 = py.max(0);
        let x1 = (px + ps).min(self.width);
        let y1 = (py + ps).min(self.height);
        if x0 >= x1 || y0 >= y1 {
            return false;
        }
        let rw = (x1 - x0) as usize;
        let rh = (y1 - y0) as usize;
        let stride = self.width as usize;
        let mut saved = Vec::with_capacity(rw * rh);
        {
            let buf = self.buf_mut();
            for ry in y0..y1 {
                let row = ry as usize * stride;
                for rx in x0..x1 {
                    saved.push(buf[row + rx as usize]);
                }
            }
        }
        let ok = DrawIconEx(
            self.dc,
            px,
            py,
            icon as HICON,
            ps,
            ps,
            0,
            null_mut(),
            DI_NORMAL,
        ) != 0;
        GdiFlush();
        if ok {
            let buf = self.buf_mut();
            let mut k = 0;
            for ry in y0..y1 {
                let row = ry as usize * stride;
                for rx in x0..x1 {
                    let cur = buf[row + rx as usize];
                    let prev = saved[k];
                    k += 1;
                    if cur != prev {
                        let a = (cur >> 24) & 255;
                        let pa = (prev >> 24) & 255;
                        if a < pa {
                            buf[row + rx as usize] = (cur & 0x00ffffff) | (pa.max(245) << 24);
                        }
                    }
                }
            }
        }
        ok
    }
    unsafe fn logo(&self, x: i32, y: i32) {
        let (xf, yf) = (x as f32, y as f32);
        self.fill_round_grad(
            xf,
            yf,
            28.0,
            28.0,
            8.0,
            Rgba(38, 148, 255, 255),
            Rgba(12, 108, 240, 255),
        );
        self.fill_round_grad(
            xf + 5.0,
            yf + 6.0,
            14.0,
            12.0,
            3.0,
            Rgba(218, 242, 255, 235),
            Rgba(195, 230, 255, 235),
        );
        self.fill_round_grad(
            xf + 9.0,
            yf + 10.0,
            14.0,
            12.0,
            3.0,
            Rgba(255, 255, 255, 255),
            Rgba(240, 248, 255, 255),
        );
        self.fill_round_grad(
            xf + 11.0,
            yf + 12.0,
            10.0,
            8.0,
            2.0,
            Rgba(45, 145, 255, 255),
            Rgba(20, 120, 245, 255),
        );
    }
    unsafe fn pin(&self, x: i32, y: i32, blue: bool) {
        let col = if blue {
            Rgba(14, 118, 245, 245)
        } else {
            Rgba(52, 68, 92, 230)
        };
        let (xf, yf) = (x as f32, y as f32);
        self.fill_round_grad(xf + 3.0, yf + 1.0, 10.0, 2.2, 1.1, col, col);
        self.fill_round_grad(xf + 5.0, yf + 2.5, 6.0, 6.5, 1.0, col, col);
        self.fill_round_grad(xf + 2.0, yf + 8.0, 12.0, 2.8, 1.4, col, col);
        self.fill_round_grad(xf + 7.0, yf + 10.0, 2.0, 5.5, 1.0, col, col);
    }
    unsafe fn close_button(
        &self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        sel: bool,
        hot: bool,
        pressed: bool,
    ) {
        let (top, bot, rim, fg) = if hot && pressed {
            (
                Rgba(210, 44, 48, 235),
                Rgba(178, 32, 38, 240),
                Rgba(255, 195, 195, 180),
                Rgba(255, 255, 255, 255),
            )
        } else if hot {
            (
                Rgba(242, 74, 78, 225),
                Rgba(218, 48, 56, 230),
                Rgba(255, 220, 220, 200),
                Rgba(255, 255, 255, 255),
            )
        } else if sel {
            (
                Rgba(255, 255, 255, 185),
                Rgba(225, 238, 255, 165),
                Rgba(255, 255, 255, 215),
                Rgba(52, 72, 102, 230),
            )
        } else {
            (
                Rgba(255, 255, 255, 145),
                Rgba(236, 242, 252, 125),
                Rgba(255, 255, 255, 185),
                Rgba(78, 92, 114, 215),
            )
        };
        let (xf, yf, wf, hf) = (x as f32, y as f32, w as f32, h as f32);
        let r = wf.min(hf) * 0.5;
        self.fill_round_grad(xf, yf, wf, hf, r, top, bot);
        self.stroke_round_grad(
            xf,
            yf,
            wf,
            hf,
            r,
            1.0,
            rim,
            Rgba(rim.0, rim.1, rim.2, (rim.3 / 2).max(40)),
        );
        let cx = xf + wf * 0.5;
        let cy = yf + hf * 0.5;
        let d = 3.8;
        self.line_aa(cx - d, cy - d, cx + d, cy + d, 1.7, fg);
        self.line_aa(cx + d, cy - d, cx - d, cy + d, 1.7, fg);
    }
    unsafe fn tint(&self, bg_blur: &[u32], menu: bool) {
        let stride = self.width as usize;
        let h = self.height.max(1) as f32;
        let w = self.width.max(1) as f32;
        let has_bg = bg_blur.len() == (self.width * self.height) as usize;
        let buf = self.buf_mut();
        for py in 0..self.height {
            let ty = py as f32 / h;
            let row = py as usize * stride;
            let top_sheen = (1.0 - ty * 3.8).clamp(0.0, 1.0);
            let top_sheen2 = top_sheen * top_sheen;
            let bot_glow = ((ty - 0.72) / 0.28).clamp(0.0, 1.0);
            for px in 0..self.width {
                let tx = px as f32 / w;
                let hx_curve = 1.0 - ((tx - 0.5) * 2.0).powi(2) * 0.45;
                let sheen = top_sheen2 * hx_curve;

                let tr = lerp_u8(245, 228, ty)
                    .saturating_add((sheen * 10.0) as u8)
                    .saturating_add((bot_glow * 6.0) as u8);
                let tg = lerp_u8(249, 236, ty)
                    .saturating_add((sheen * 6.0) as u8)
                    .saturating_add((bot_glow * 7.0) as u8);
                let tb = lerp_u8(255, 248, ty);
                let tint_a = lerp_u8(
                    if menu { 112 } else { 62 },
                    if menu { 96 } else { 44 },
                    (ty * 1.15).min(1.0),
                )
                .saturating_add((sheen * 26.0) as u8)
                .saturating_add((bot_glow * 12.0) as u8);

                if has_bg {
                    let bp = bg_blur[row + px as usize];
                    let br = ((bp >> 16) & 255) as u8;
                    let bg = ((bp >> 8) & 255) as u8;
                    let bb = (bp & 255) as u8;
                    let inv = 255 - tint_a as u32;
                    let ta = tint_a as u32;
                    let or = ((tr as u32 * ta + br as u32 * inv + 127) / 255) as u8;
                    let og = ((tg as u32 * ta + bg as u32 * inv + 127) / 255) as u8;
                    let ob = ((tb as u32 * ta + bb as u32 * inv + 127) / 255) as u8;
                    buf[row + px as usize] = premul(or, og, ob, 238);
                } else {
                    buf[row + px as usize] = premul(tr, tg, tb, tint_a);
                }
            }
        }
    }
    unsafe fn backdrop(&self, bg_blur: &[u32], menu: bool) {
        let h = self.height.max(1) as f32;
        let w = self.width.max(1) as f32;
        let lw = w / self.scale;
        let lh = h / self.scale;
        let radius = self
            .pf(if menu { 11.0 } else { 16.0 })
            .min(w * 0.5)
            .min(h * 0.5);
        let cx = w * 0.5;
        let cy = h * 0.5;
        let hx = w * 0.5;
        let hy = h * 0.5;
        let step = if menu { 1 } else { sample_step(self.scale) };
        let sw = (self.width + step - 1) / step;
        let sh = (self.height + step - 1) / step;
        if step == 1 {
            self.tint(bg_blur, menu);
        } else {
            let mut pixels = vec![0; (sw * sh) as usize];
            let small = Canvas {
                width: sw,
                height: sh,
                ptr: pixels.as_mut_ptr(),
                scale: self.scale / step as f32,
                dc: null_mut(),
            };
            small.tint(bg_blur, menu);
            expand_glass(&pixels, self.buf_mut(), self.width as usize, step as usize);
        }
        // Only the four corners need rounded-rectangle coverage.
        let buf = self.buf_mut();
        let edge = radius.ceil() as i32;
        for y in 0..edge {
            for x in 0..edge {
                let d = sdf_round_rect(x as f32 + 0.5, y as f32 + 0.5, cx, cy, hx, hy, radius);
                if d > -0.5 {
                    let t = ((0.5 - d).max(0.0) * 256.0).round() as u32;
                    for py in [y, self.height - 1 - y] {
                        for px in [x, self.width - 1 - x] {
                            let p = &mut buf[(py * self.width + px) as usize];
                            *p = mix_pixels(0, *p, t);
                        }
                    }
                }
            }
        }

        // Top curved liquid specular sheen band
        self.fill_round_grad(
            10.0,
            1.5,
            (lw - 20.0).max(1.0),
            if menu { 14.0 } else { 24.0 },
            if menu { 7.0 } else { 11.0 },
            Rgba(255, 255, 255, 86),
            Rgba(255, 255, 255, 0),
        );

        // Very soft inner depth shadow at bottom/edges for glass thickness
        self.stroke_round_grad(
            1.8,
            1.8,
            (lw - 3.6).max(1.0),
            (lh - 3.6).max(1.0),
            if menu { 9.5 } else { 14.5 },
            1.4,
            Rgba(255, 255, 255, 92),
            Rgba(24, 42, 72, 30),
        );

        // Crisp outer specular liquid-glass rim
        self.stroke_round_grad(
            0.5,
            0.5,
            (lw - 1.0).max(1.0),
            (lh - 1.0).max(1.0),
            if menu { 10.5 } else { 15.5 },
            1.4,
            Rgba(255, 255, 255, 232),
            Rgba(226, 240, 255, 130),
        );
    }
    // Cache only the three static card styles. Window titles, icons and
    // controls remain live, and no desktop pixels are stored in these tiles.
    unsafe fn card(&self, x: i32, y: i32, sel: bool, hot: bool) {
        #[derive(Default)]
        struct Tiles {
            scale: f32,
            styles: [Vec<u32>; 3],
        }
        thread_local! {
            static CARDS: std::cell::RefCell<Tiles> = Default::default();
        }
        let (left, top) = (self.p(x), self.p(y));
        let width = self.p(236) + 1;
        let height = self.p(171) + 1;
        if left < 0 || top < 0 || left + width > self.width || top + height > self.height {
            self.card_surface(x as f32, y as f32, sel, hot);
            return;
        }
        CARDS.with(|cell| {
            let mut tiles = cell.borrow_mut();
            if tiles.scale != self.scale {
                *tiles = Tiles {
                    scale: self.scale,
                    ..Default::default()
                };
            }
            let pixels = &mut tiles.styles[if sel { 2 } else { hot as usize }];
            if pixels.is_empty() {
                pixels.resize((width * height) as usize, 0);
                let tile = Canvas {
                    width,
                    height,
                    scale: self.scale,
                    ptr: pixels.as_mut_ptr(),
                    dc: null_mut(),
                };
                tile.card_surface(0.0, 0.0, sel, hot);
            }
            let stride = self.width as usize;
            let dst = &mut self.buf_mut()[(top * self.width + left) as usize..];
            for (row, src) in dst
                .chunks_mut(stride)
                .zip(pixels.chunks_exact(width as usize))
            {
                for (d, &p) in row.iter_mut().zip(src) {
                    *d = composite(*d, p);
                }
            }
        });
    }

    unsafe fn card_surface(&self, xf: f32, yf: f32, sel: bool, hot: bool) {
        // Soft ambient glass shadow
        self.fill_round_grad(
            xf + 1.0,
            yf + 3.0,
            234.0,
            168.0,
            16.0,
            Rgba(16, 30, 56, if sel { 34 } else { 22 }),
            Rgba(16, 30, 56, if sel { 50 } else { 30 }),
        );
        // Frosted Liquid Glass card body (slightly more legible than the clear outer glass tray)
        let (card_top, card_bot, rim_top, rim_bot, rim_w) = if sel {
            (
                Rgba(240, 248, 255, 198),
                Rgba(212, 232, 255, 174),
                Rgba(22, 128, 252, 242),
                Rgba(68, 162, 255, 220),
                2.2,
            )
        } else if hot {
            (
                Rgba(255, 255, 255, 172),
                Rgba(236, 244, 255, 146),
                Rgba(255, 255, 255, 238),
                Rgba(136, 192, 255, 180),
                1.5,
            )
        } else {
            (
                Rgba(255, 255, 255, 138),
                Rgba(240, 246, 255, 112),
                Rgba(255, 255, 255, 218),
                Rgba(255, 255, 255, 108),
                1.15,
            )
        };
        self.fill_round_grad(xf, yf, 236.0, 168.0, 16.0, card_top, card_bot);
        // Delicate top-edge specular sheen inside card
        self.fill_round_grad(
            xf + 2.0,
            yf + 1.5,
            232.0,
            24.0,
            14.0,
            Rgba(255, 255, 255, if sel { 112 } else { 82 }),
            Rgba(255, 255, 255, 0),
        );
        // Specular rim border
        self.stroke_round_grad(xf, yf, 236.0, 168.0, 16.0, rim_w, rim_top, rim_bot);
        // Frosted thumbnail well
        self.fill_round_grad(
            xf + 9.0,
            yf + 40.0,
            218.0,
            119.0,
            10.0,
            if sel {
                Rgba(210, 228, 250, 120)
            } else {
                Rgba(226, 234, 246, 108)
            },
            if sel {
                Rgba(224, 238, 254, 96)
            } else {
                Rgba(236, 242, 252, 86)
            },
        );
        self.stroke_round_grad(
            xf + 9.0,
            yf + 40.0,
            218.0,
            119.0,
            10.0,
            1.0,
            Rgba(255, 255, 255, 125),
            Rgba(255, 255, 255, 70),
        );
    }

    unsafe fn folder_icon(&self, x: i32, y: i32) {
        let (x, y) = (x as f32, y as f32);
        self.fill_round_grad(
            x,
            y + 2.,
            10.,
            7.,
            2.,
            Rgba(255, 194, 72, 255),
            Rgba(231, 142, 22, 255),
        );
        self.fill_round_grad(
            x,
            y + 5.,
            21.,
            13.,
            3.,
            Rgba(255, 221, 113, 255),
            Rgba(251, 168, 36, 255),
        );
        self.stroke_round_grad(
            x,
            y + 5.,
            21.,
            13.,
            3.,
            1.,
            Rgba(255, 244, 193, 255),
            Rgba(211, 123, 17, 245),
        );
    }
    unsafe fn folder_card(&self, s: &State, i: usize, n: u32, x: i32, y: i32) {
        let id = s.ids[i];
        let members = s.order.members(id);
        self.folder_icon(x + 13, y + 11);
        let title = &s.order.names[&n];
        self.text(x + 41, y + 7, 132, 27, title, 13, true, 0x142238, 0);
        if s.order.pinned(id) {
            self.pin(x + 176, y + 13, true);
        }
        self.fill_round_grad(
            x as f32 + 196.,
            y as f32 + 10.,
            27.,
            21.,
            10.,
            Rgba(255, 255, 255, 200),
            Rgba(222, 237, 254, 215),
        );
        self.text(
            x + 193,
            y + 7,
            33,
            27,
            &members.len().to_string(),
            13,
            true,
            0x185b9c,
            DT_CENTER,
        );
        for (j, &member) in members.iter().take(4).enumerate() {
            let Some(win) = s.items.iter().find(|w| w.id == member) else {
                continue;
            };
            let left = x + 14 + (j % 2) as i32 * 106;
            let top = y + 45 + (j / 2) as i32 * 55;
            self.fill_round_grad(
                left as f32,
                top as f32,
                102.,
                50.,
                8.,
                Rgba(255, 255, 255, 185),
                Rgba(240, 247, 255, 160),
            );
            if j == 3 && members.len() > 4 {
                self.text(
                    left,
                    top,
                    102,
                    50,
                    &format!("+{}", members.len() - 3),
                    16,
                    true,
                    0x2c6096,
                    DT_CENTER,
                );
            } else {
                if !self.draw_icon(left + 40, top + 4, 22, win.icon) {
                    let color = [
                        (44, 126, 224),
                        (20, 145, 123),
                        (134, 85, 205),
                        (216, 112, 39),
                    ][j];
                    self.fill_round_grad(
                        (left + 40) as f32,
                        (top + 4) as f32,
                        22.,
                        22.,
                        6.,
                        Rgba(color.0, color.1, color.2, 236),
                        Rgba(color.0, color.1, color.2, 255),
                    );
                    self.text(
                        left + 40,
                        top + 4,
                        22,
                        22,
                        &win.title.chars().take(1).collect::<String>(),
                        12,
                        true,
                        0xffffff,
                        DT_CENTER,
                    );
                }
                self.text(
                    left + 4,
                    top + 27,
                    94,
                    20,
                    &win.title,
                    11,
                    false,
                    0x234464,
                    DT_CENTER,
                );
            }
        }
    }
    unsafe fn body(&self, s: &State) {
        let mut cache = s.backdrop.borrow_mut();
        if cache.len() != (self.width * self.height) as usize {
            if s.features.on(Glass) {
                self.backdrop(&s.bg_blur, false);
            } else {
                self.buf_mut().fill(0);
                self.fill_round_grad(
                    0.,
                    0.,
                    s.width as f32,
                    s.height as f32,
                    16.,
                    Rgba(246, 250, 255, 255),
                    Rgba(224, 235, 249, 255),
                );
            }
            self.title(s.width);
            cache.clear();
            cache.extend_from_slice(self.buf_mut());
        } else {
            self.buf_mut().copy_from_slice(&cache);
        }

        for i in s.range() {
            let (x, y) = s.xy(i);
            let (xf, yf) = (x as f32, y as f32);
            let sel = s.sel == i;
            let hot = s.hover == Some(i);

            self.card(x, y, sel, hot);
            if let Some((to, action)) = s.drop_target {
                if i == to {
                    let title = match action {
                        Some(Action::Merge(..)) => i18n::tr("新建文件夹", "New Folder"),
                        Some(Action::Join(..)) => i18n::tr("加入文件夹", "Add to Folder"),
                        _ => i18n::tr("移动到这里", "Move Here"),
                    };
                    self.fill_round_grad(
                        xf + 3.,
                        yf + 3.,
                        230.,
                        162.,
                        14.,
                        Rgba(229, 244, 255, 255),
                        Rgba(182, 217, 255, 255),
                    );
                    self.stroke_round_grad(
                        xf,
                        yf,
                        236.,
                        168.,
                        16.,
                        3.,
                        Rgba(21, 112, 240, 255),
                        Rgba(54, 145, 252, 255),
                    );
                    if action.is_some() {
                        self.folder_icon(x + 108, y + 40);
                    }
                    self.text(x + 7, y + 63, 222, 32, title, 17, true, 0x0b4482, DT_CENTER);
                    self.text(
                        x + 7,
                        y + 97,
                        222,
                        25,
                        match action {
                            Some(Action::Join(_, n)) => &s.order.names[&n],
                            Some(Action::Merge(..)) => &s.item(i).title,
                            _ => i18n::tr("松开鼠标确认", "Release to confirm"),
                        },
                        12,
                        false,
                        0x265a8d,
                        DT_CENTER,
                    );
                    continue;
                }
            }
            let folder = s.order.folder(s.ids[i]);
            if folder != 0 {
                self.folder_card(s, i, folder, x, y);
                continue;
            }
            let win = s.item(i);
            let ok = self.draw_icon(x + 13, y + 11, 20, win.icon);
            if !ok {
                let palette = [
                    (42, 134, 252),
                    (255, 135, 100),
                    (148, 100, 222),
                    (53, 175, 136),
                    (231, 105, 146),
                    (83, 105, 223),
                ];
                let (r, g, b) = palette[i % 6];
                self.fill_round_grad(
                    xf + 13.0,
                    yf + 11.0,
                    20.0,
                    20.0,
                    6.0,
                    Rgba(r, g, b, 235),
                    Rgba(
                        r.saturating_sub(18),
                        g.saturating_sub(18),
                        b.saturating_sub(18),
                        240,
                    ),
                );
                self.text(
                    x + 13,
                    y + 10,
                    20,
                    21,
                    &format!("{}", i + 1),
                    12,
                    true,
                    0xffffff,
                    DT_CENTER,
                );
            }
            let is_pinned = s.order.pinned(win.id);
            self.text(
                x + 41,
                y + 7,
                if is_pinned { 134 } else { 159 },
                27,
                &win.title,
                13,
                true,
                0x142238,
                0,
            );
            if is_pinned {
                // Liquid glass pin capsule
                self.fill_round_grad(
                    xf + 180.0,
                    yf + 9.0,
                    22.0,
                    22.0,
                    11.0,
                    Rgba(230, 243, 255, 200),
                    Rgba(206, 229, 255, 175),
                );
                self.stroke_round_grad(
                    xf + 180.0,
                    yf + 9.0,
                    22.0,
                    22.0,
                    11.0,
                    1.0,
                    Rgba(255, 255, 255, 220),
                    Rgba(120, 180, 255, 140),
                );
                self.pin(x + 183, y + 12, true);
            }
            let (cx, cy, cw, ch) = s.close_rect(i);
            let hot_close =
                s.hover_close == Some(i) && (s.press_close.is_none() || s.press_close == Some(i));
            self.close_button(cx, cy, cw, ch, sel, hot_close, s.press_close == Some(i));

            if !s.thumbs.iter().any(|(j, _)| *j == i) {
                if s.demo {
                    let cols = [
                        (153, 207, 255),
                        (194, 183, 245),
                        (255, 197, 159),
                        (152, 221, 204),
                        (240, 180, 214),
                        (157, 175, 235),
                    ];
                    let (r, g, b) = cols[i % 6];
                    let c = Rgba(r, g, b, 230);
                    self.fill_round_grad(xf + 17.0, yf + 46.0, 202.0, 107.0, 7.0, c, c);
                    self.fill_round_grad(
                        xf + 45.0,
                        yf + 58.0,
                        146.0,
                        83.0,
                        6.0,
                        Rgba(253, 253, 255, 245),
                        Rgba(246, 249, 255, 245),
                    );
                    self.fill_round_grad(
                        xf + 50.0,
                        yf + 63.0,
                        36.0,
                        73.0,
                        4.0,
                        Rgba(232, 238, 246, 240),
                        Rgba(232, 238, 246, 240),
                    );
                    for j in 0..4 {
                        self.fill_round_grad(
                            xf + 55.0,
                            yf + 71.0 + j as f32 * 12.0,
                            25.0,
                            4.0,
                            2.0,
                            Rgba(203, 214, 231, 240),
                            Rgba(203, 214, 231, 240),
                        );
                    }
                    self.fill_round_grad(xf + 93.0, yf + 66.0, 89.0, 31.0, 4.0, c, c);
                    for j in 0..3 {
                        self.fill_round_grad(
                            xf + 93.0,
                            yf + 104.0 + j as f32 * 10.0,
                            (84 - j * 12) as f32,
                            4.0,
                            2.0,
                            Rgba(224, 230, 240, 240),
                            Rgba(224, 230, 240, 240),
                        );
                    }
                } else if win.icon != 0 {
                    // Minimalist: show centered app icon only, no extra text hints
                    self.draw_icon(x + 98, y + 79, 40, win.icon);
                }
            }
        }
    }
    unsafe fn title(&self, logical_w: i32) {
        let title_w = if i18n::is_zh() { 84.0 } else { 142.0 };
        let title_x = (logical_w as f32 - title_w) * 0.5;
        self.fill_round_grad(
            title_x,
            14.0,
            title_w,
            28.0,
            14.0,
            Rgba(255, 255, 255, 108),
            Rgba(242, 248, 255, 76),
        );
        self.stroke_round_grad(
            title_x,
            14.0,
            title_w,
            28.0,
            14.0,
            1.0,
            Rgba(255, 255, 255, 168),
            Rgba(255, 255, 255, 72),
        );
        self.text(
            0,
            12,
            logical_w,
            32,
            i18n::tr("定序", "WindowLoop"),
            17,
            true,
            0x0f1b2e,
            DT_CENTER,
        );
    }
    unsafe fn menu_body(&self, s: &State) {
        self.backdrop(&[], true);
        for (row, (title, action)) in s.menu_rows().iter().enumerate() {
            let y = 5 + row as i32 * folders::ROW;
            let hot = s.menu_hover == Some(row);
            let bg = if hot {
                Rgba(202, 228, 255, 255)
            } else {
                Rgba(244, 249, 255, 248)
            };
            self.fill_round_grad(
                4.,
                y as f32,
                (folders::MENU_W - 8) as f32,
                (folders::ROW - 1) as f32,
                7.,
                bg,
                bg,
            );
            let color = if matches!(action, Action::Dissolve(_)) {
                0xab3734
            } else {
                0x133b68
            };
            match action {
                Action::Pin(_) => self.pin(13, y + 10, true),
                Action::Create(_) | Action::Join(_, _) => self.folder_icon(11, y + 8),
                _ => {}
            }
            self.text(38, y, 174, folders::ROW, title, 13, true, color, 0);
        }
    }
}

unsafe fn canvas(h: HDC, width: i32, height: i32, scale: f32) -> (Canvas, HBITMAP, HGDIOBJ) {
    let dc = CreateCompatibleDC(h);
    let mut info: BITMAPINFO = zeroed();
    let v = &mut info.bmiHeader;
    v.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    v.biWidth = width;
    v.biHeight = -height;
    v.biPlanes = 1;
    v.biBitCount = 32;
    let mut ptr = null_mut();
    let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut ptr, null_mut(), 0);
    let old = SelectObject(dc, bmp);
    (
        Canvas {
            dc,
            ptr: ptr.cast(),
            width,
            height,
            scale,
        },
        bmp,
        old,
    )
}

pub unsafe fn render(s: &State, menu: bool) {
    let h = hwnd(if menu { s.menu } else { s.h });
    let screen = GetDC(null_mut());
    if screen.is_null() {
        return;
    }
    let (a, b) = if menu {
        (folders::MENU_W, s.menu_height())
    } else {
        (s.width, s.height)
    };
    let (c, bmp, old) = canvas(screen, s.px(a), s.px(b), s.scale);
    if !c.ptr.is_null() {
        if menu {
            c.menu_body(s);
        } else {
            c.body(s);
        }
        GdiFlush();
        let (ox, oy) = if menu { s.menu_origin } else { s.origin };
        let dst_pt = POINT { x: ox, y: oy };
        let src_pt = POINT { x: 0, y: 0 };
        let sz = SIZE {
            cx: c.width,
            cy: c.height,
        };
        let bf = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        UpdateLayeredWindow(h, screen, &dst_pt, &sz, c.dc, &src_pt, 0, &bf, ULW_ALPHA);
        if s.demo && !menu {
            let buf =
                std::slice::from_raw_parts(c.ptr.cast::<u8>(), (c.width * c.height * 4) as usize);
            let _ = std::fs::write("sample.bgra", buf);
        }
    }
    SelectObject(c.dc, old);
    DeleteObject(bmp);
    DeleteDC(c.dc);
    ReleaseDC(null_mut(), screen);
}

pub unsafe fn app_icon() -> HICON {
    let (c, bmp, old) = canvas(null_mut(), 56, 56, 2.0);
    if c.ptr.is_null() {
        return CopyIcon(LoadIconW(null_mut(), IDI_APPLICATION));
    }
    std::slice::from_raw_parts_mut(c.ptr, 56 * 56).fill(0);
    c.logo(0, 0);
    GdiFlush();
    SelectObject(c.dc, old);
    let mask = CreateBitmap(56, 56, 1, 1, null());
    let icon = CreateIconIndirect(&ICONINFO {
        fIcon: 1,
        xHotspot: 0,
        yHotspot: 0,
        hbmMask: mask,
        hbmColor: bmp,
    });
    DeleteObject(mask);
    DeleteObject(bmp);
    DeleteDC(c.dc);
    icon
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glass_interpolation_handles_partial_and_single_pixel_rows() {
        let mut out = vec![0; 5 * 4];
        expand_glass(
            &[0xff000000, 0xff0000ff, 0xff00ff00, 0xffffffff],
            &mut out,
            5,
            3,
        );
        assert_eq!(out[0], 0xff000000);
        assert_eq!(out[1], 0xff000055);
        assert_eq!(out[4], 0xff0000ff);
        assert_eq!(out[5], 0xff005500);
        assert_eq!(out[19], 0xffffffff);
        expand_glass(&[0x80704020], &mut out, 5, 7);
        assert_eq!(out, [0x80704020; 20]);
    }

    #[test]
    fn cached_card_blending_matches_source_over() {
        for a in 0..=255 {
            for dst in [0, 0x80553108, 0xff102345, 0xffffffff] {
                let src = premul(248, 132, 22, a);
                assert_eq!(composite(dst, src), blend_over(dst, 248, 132, 22, a));
            }
        }
    }

    #[test]
    fn card_cache_respects_scale_and_selection() {
        for scale in [1.0, 2.25, 1.0] {
            let mut pixels = vec![0u32; 600 * 420];
            let c = Canvas {
                dc: null_mut(),
                scale,
                ptr: pixels.as_mut_ptr(),
                width: 600,
                height: 420,
            };
            let mut colors = vec![];
            for (sel, hot) in [(false, false), (false, true), (true, false), (false, false)] {
                pixels.fill(0);
                unsafe { c.card(4, 4, sel, hot) };
                colors.push(pixels[(c.p(100) * 600 + c.p(118)) as usize]);
                assert_eq!(pixels[0], 0);
                assert_eq!(pixels[(c.p(180) * 600 + c.p(118)) as usize], 0);
            }
            assert_ne!(colors[0], colors[1]);
            assert_ne!(colors[1], colors[2]);
            assert_eq!(colors[0], colors[3]);
        }
    }

    #[test]
    fn fast_fill_and_stroke_round_grad() {
        let mut pixels = vec![0u32; 240 * 180];
        let c = Canvas {
            dc: null_mut(),
            scale: 1.0,
            ptr: pixels.as_mut_ptr(),
            width: 240,
            height: 180,
        };
        unsafe {
            c.fill_round_grad(
                10.0,
                10.0,
                200.0,
                140.0,
                16.0,
                Rgba(255, 255, 255, 180),
                Rgba(220, 235, 255, 160),
            );
            // Center pixel must be filled with non-zero alpha
            let center = pixels[80 * 240 + 110];
            assert!((center >> 24) > 140);
            // Outside pixel must remain 0
            assert_eq!(pixels[0], 0);
            let before_center = center;
            c.stroke_round_grad(
                10.0,
                10.0,
                200.0,
                140.0,
                16.0,
                2.0,
                Rgba(22, 128, 252, 240),
                Rgba(68, 162, 255, 220),
            );
            // Center pixel must be untouched by stroke
            assert_eq!(pixels[80 * 240 + 110], before_center);
            // Top border pixel must be tinted by stroke
            assert_ne!(pixels[10 * 240 + 110], before_center);
        }
    }

    #[test]
    fn backdrop_preserves_translucent_alpha() {
        let mut pixels = vec![0u32; 300 * 200];
        let c = Canvas {
            dc: null_mut(),
            scale: 1.0,
            ptr: pixels.as_mut_ptr(),
            width: 300,
            height: 200,
        };
        unsafe {
            c.backdrop(&[], false);
            // Corner pixel outside rounded rect must be completely transparent
            assert_eq!(pixels[0], 0);
            let center = pixels[100 * 300 + 150];
            let a = (center >> 24) & 255;
            let r = (center >> 16) & 255;
            let g = (center >> 8) & 255;
            let b = center & 255;
            // Fallback backdrop without capture must stay translucent (~40..90)
            assert!(a >= 35 && a <= 95, "unexpected center alpha: {a}");
            // Premultiplied RGB channels must not exceed alpha
            assert!(
                r <= a && g <= a && b <= a,
                "non-premultiplied pixel: ({r},{g},{b},{a})"
            );
        }
    }

    #[test]
    fn liquid_glass_blurs_and_shows_background_stripes() {
        let step = sample_step(1.0) as usize;
        let (w, h) = (300usize.div_ceil(step), 200usize.div_ceil(step));
        let mut bg = vec![0u32; w * h];
        for y in 0..h {
            for x in 0..w {
                bg[y * w + x] = if x * step < 100 {
                    0xFFFF_2020 // red stripe
                } else if x * step < 200 {
                    0xFF20_E040 // green stripe
                } else {
                    0xFF20_60FF // blue stripe
                };
            }
        }
        box_blur_3pass(&mut bg, w, h, 14 / step);
        // Boundary between red and green (x=100) must be smoothly blended
        let seam = bg[(100 / step) * w + 100 / step];
        let sr = (seam >> 16) & 255;
        let sg = (seam >> 8) & 255;
        assert!(
            sr > 80 && sg > 80,
            "seam should blend red & green: r={sr}, g={sg}"
        );

        let (w, h) = (300usize, 200usize);
        let mut pixels = vec![0u32; w * h];
        let c = Canvas {
            dc: null_mut(),
            scale: 1.0,
            ptr: pixels.as_mut_ptr(),
            width: w as i32,
            height: h as i32,
        };
        unsafe {
            c.backdrop(&bg, false);
            // Outside rounded corner must be 0
            assert_eq!(pixels[0], 0);
            // Over red stripe: R dominates G and B
            let pr = pixels[100 * w + 40];
            assert!(((pr >> 16) & 255) > ((pr >> 8) & 255) + 40);
            // Over green stripe: G dominates R and B
            let pg = pixels[100 * w + 150];
            assert!(((pg >> 8) & 255) > ((pg >> 16) & 255) + 40);
            // Over blue stripe: B dominates R and G
            let pb = pixels[100 * w + 260];
            assert!((pb & 255) > ((pb >> 16) & 255) + 40);
        }
    }
}
