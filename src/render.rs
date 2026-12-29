use crate::{engine::*, model::*};
use std::{
    mem::{size_of, zeroed},
    ops::Range,
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, SIZE},
    Graphics::Gdi::*,
    UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA},
};

const WHITE: u32 = 0xf5fbff;
const DARK: u32 = 0x202c44;
const ICE: u32 = 0xb3d5ee;
const RED: u32 = 0xe74751;
const ORANGE: u32 = 0xff952d;

struct Image {
    path: String,
    remove_bg: bool,
    pixels: Option<image::RgbaImage>,
}

fn load(path: &str, remove_bg: bool) -> Option<image::RgbaImage> {
    let mut reader = image::ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let mut img = reader.decode().ok()?.into_rgba8();
    if remove_bg && img.pixels().all(|p| p[3] >= 245) {
        let bg = *img.get_pixel(0, 0);
        for p in img.pixels_mut() {
            let diff = (0..3)
                .map(|k| (bg[k] as i32 - p[k] as i32).pow(2))
                .sum::<i32>();
            if diff < 1800 {
                *p = image::Rgba([0, 0, 0, 0]);
            }
        }
    }
    let (w, h) = img.dimensions();
    let scale = (110. / w as f32).min(68. / h as f32);
    Some(image::imageops::resize(
        &img,
        (w as f32 * scale).max(1.) as u32,
        (h as f32 * scale).max(1.) as u32,
        image::imageops::FilterType::Triangle,
    ))
}

pub struct Surface {
    m: Monitor,
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    dirty: Vec<Range<usize>>,
    image: Image,
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

impl Surface {
    pub fn new(m: Monitor) -> Option<Self> {
        let (w, h) = (m.right.checked_sub(m.left)?, m.bottom.checked_sub(m.top)?);
        if w <= 0 || h <= 0 || w.checked_mul(h)? > i32::MAX / 4 {
            return None;
        }
        unsafe {
            let mut info: BITMAPINFO = zeroed();
            info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = w;
            info.bmiHeader.biHeight = -h;
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            info.bmiHeader.biCompression = BI_RGB;
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return None;
            }
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bitmap.is_null() {
                DeleteDC(dc);
                return None;
            }
            let old = SelectObject(dc, bitmap);
            if old.is_null() {
                DeleteObject(bitmap);
                DeleteDC(dc);
                return None;
            }
            bits.cast::<u32>().write_bytes(0, (w * h) as usize);
            Some(Self {
                m,
                dc,
                bitmap,
                old,
                bits: bits.cast(),
                dirty: Vec::new(),
                image: Image {
                    path: String::new(),
                    remove_bg: false,
                    pixels: None,
                },
            })
        }
    }

    fn draw(&mut self, hwnd: HWND, paint: impl FnOnce(&mut Canvas, &Image)) {
        let m = self.m;
        let (w, h) = (m.right - m.left, m.bottom - m.top);
        // Top-down 32-bit DIB rows have no padding. Its lifetime and mutable access are owned by this surface.
        let pixels = unsafe { std::slice::from_raw_parts_mut(self.bits, (w * h) as usize) };
        for r in self.dirty.drain(..) {
            pixels[r].fill(0);
        }
        let mut canvas = Canvas {
            w,
            h,
            pixels,
            dirty: &mut self.dirty,
        };
        paint(&mut canvas, &self.image);
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        unsafe {
            UpdateLayeredWindow(
                hwnd,
                null_mut(),
                &POINT {
                    x: m.left,
                    y: m.top,
                },
                &SIZE { cx: w, cy: h },
                self.dc,
                &POINT { x: 0, y: 0 },
                0,
                &blend,
                ULW_ALPHA,
            );
        }
    }

    pub fn overlay(
        &mut self,
        hwnd: HWND,
        e: &Engine,
        s: &Settings,
        index: usize,
        masks: &[Window],
    ) {
        let m = self.m;
        if s.plow_type == 4 && (self.image.path != s.image || self.image.remove_bg != s.remove_bg) {
            self.image = Image {
                path: s.image.clone(),
                remove_bg: s.remove_bg,
                pixels: load(&s.image, s.remove_bg),
            };
        }
        let (ox, oy) = (m.left as f32, m.top as f32);
        let floor = m.floor - m.top;
        self.draw(hwnd, |c, img| {
            for d in e.drifts.iter().rev() {
                let r = d.rect;
                if r.right <= m.left || r.left >= m.right || r.bottom <= m.top || r.top >= m.bottom
                {
                    continue;
                }
                let (x, y) = (r.left - m.left, r.top - m.top);
                c.occlude(x, y, r.right - m.left, r.bottom - m.top);
                if s.window_drifts {
                    c.drift(x, y, &d.heights);
                }
                if s.garland != 0 {
                    c.garland(x, (y - 10).max(4), r.right - r.left, e.time, s.garland);
                }
            }
            if let Some(b) = e.bottom.get(index) {
                c.drift(0, floor, b);
            }
            for sm in &e.snowmen {
                c.snowman(sm, ox, oy);
            }
            for b in e
                .balls
                .iter()
                .chain(e.rolling.iter())
                .chain(e.buddy_roll.iter())
            {
                c.ball(b.x - ox, b.y - oy, b.radius, b.shape);
            }
            if let Some(p) = e.plows.get(index).filter(|p| p.active) {
                c.plow(
                    (p.x - ox).round() as i32,
                    floor,
                    p.dir as i32,
                    p.phase,
                    s.plow_type,
                    img,
                );
            }
            for f in &e.flakes {
                if f.monitor != index {
                    continue;
                }
                let (x, y, r, a) = (f.x - ox, f.y - oy, f.radius, (f.alpha * 255.) as u8);
                if r < 3.3 {
                    c.oval(x, y, r, r, WHITE, a);
                } else {
                    for i in 0..3 {
                        let (dy, dx) = (f.angle + i as f32 * std::f32::consts::FRAC_PI_3).sin_cos();
                        let (dx, dy) = (dx * r * 1.35, dy * r * 1.35);
                        c.line(x - dx, y - dy, x + dx, y + dy, 1.3, WHITE, a);
                    }
                }
            }
            for p in &e.particles {
                c.oval(
                    p.x - ox,
                    p.y - oy,
                    p.radius,
                    p.radius,
                    WHITE,
                    (p.life * 355.) as u8,
                );
            }
            for r in masks {
                c.occlude(
                    r.left - m.left,
                    r.top - m.top,
                    r.right - m.left,
                    r.bottom - m.top,
                );
            }
            if s.mode == 1 {
                let (x, y) = (e.cursor.0 - ox, e.cursor.1 - oy);
                c.oval(x, y - 3., 12., 16., RED, 245);
                c.oval(x - 11., y, 6., 8., RED, 245);
                c.rect(x as i32 - 12, y as i32 + 8, 25, 8, WHITE);
                c.line(x - 5., y - 6., x + 5., y - 6., 2., WHITE, 255);
                c.line(x, y - 11., x, y - 1., 2., WHITE, 255);
            }
        });
    }

    pub fn wallpaper(&mut self, hwnd: HWND, e: &Engine, s: &Settings, _index: usize) {
        let y = self.m.floor - self.m.top - 24;
        self.draw(hwnd, |c, _| {
            if s.wallpaper == 0 {
                return;
            }
            c.rect(0, y, c.w, c.h - y, 0xe3eefb);
            if s.wallpaper == 1 {
                c.cabin(y, e);
            } else {
                c.porch(y, e.time);
            }
        });
    }
}

struct Canvas<'a> {
    w: i32,
    h: i32,
    pixels: &'a mut [u32],
    dirty: &'a mut Vec<Range<usize>>,
}

#[inline]
fn over(dst: &mut u32, rgb: u32, alpha: u8) {
    if alpha == 255 {
        *dst = 0xff000000 | rgb;
        return;
    }
    let a = alpha as u32;
    let rem = 255 - a;
    // Windows layered bitmaps use premultiplied BGRA.
    let channel =
        |shift: u32| (((rgb >> shift) & 255) * a + ((*dst >> shift) & 255) * rem + 127) / 255;
    *dst = ((a + ((*dst >> 24) * rem + 127) / 255) << 24)
        | (channel(16) << 16)
        | (channel(8) << 8)
        | channel(0);
}

impl Canvas<'_> {
    // Every dirty range belongs to one scanline. Clear only covered spans.
    fn occlude(&mut self, left: i32, top: i32, right: i32, bottom: i32) {
        let (l, r) = (left.max(0), right.min(self.w));
        if l >= r || bottom <= 0 || top >= self.h {
            return;
        }
        for span in self.dirty.iter() {
            let y = span.start as i32 / self.w;
            if y < top || y >= bottom {
                continue;
            }
            let start = span.start.max((y * self.w + l) as usize);
            let end = span.end.min((y * self.w + r) as usize);
            if start < end {
                self.pixels[start..end].fill(0);
            }
        }
    }

    fn row(&mut self, y: i32, x0: i32, x1: i32) -> &mut [u32] {
        let (l, r) = (x0.max(0), x1.min(self.w));
        if y < 0 || y >= self.h || l >= r {
            return &mut [];
        }
        let base = y * self.w;
        let range = (base + l) as usize..(base + r) as usize;
        self.dirty.push(range.clone());
        &mut self.pixels[range]
    }

    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, color: u32) {
        for j in y.max(0)..(y + h).min(self.h) {
            self.row(j, x, x + w).fill(0xff000000 | color);
        }
    }

    fn oval(&mut self, x: f32, y: f32, rx: f32, ry: f32, color: u32, a: u8) {
        if rx <= 0. || ry <= 0. || a == 0 {
            return;
        }
        for j in ((y - ry).floor() as i32).max(0)..((y + ry).ceil() as i32).min(self.h) {
            let dy = (j as f32 + 0.5 - y) / ry;
            let d = rx * (1. - dy * dy).max(0.).sqrt();
            self.span(j, x - d, x + d, color, a);
        }
    }

    fn span(&mut self, y: i32, l: f32, r: f32, color: u32, a: u8) {
        let left = l.max(0.);
        let right = r.min(self.w as f32);
        if right <= left {
            return;
        }
        let x = left.floor();
        let row = self.row(y, x as i32, right.ceil() as i32);
        if row.is_empty() {
            return;
        }
        if row.len() == 1 {
            over(&mut row[0], color, ((right - left) * a as f32) as u8);
            return;
        }
        let (first, rest) = row.split_first_mut().unwrap();
        let (last, mid) = rest.split_last_mut().unwrap();
        over(first, color, ((x + 1. - left) * a as f32) as u8);
        over(last, color, ((right + 1. - right.ceil()) * a as f32) as u8);
        if a == 255 {
            mid.fill(0xff000000 | color);
        } else {
            for p in mid {
                over(p, color, a);
            }
        }
    }

    fn line(&mut self, x: f32, y: f32, x1: f32, y1: f32, width: f32, color: u32, a: u8) {
        let (dx, dy) = (x1 - x, y1 - y);
        let count = (dx.abs().max(dy.abs()).ceil() as i32).max(1);
        let r = width * 0.5;
        for i in 0..=count {
            let t = i as f32 / count as f32;
            let (xx, yy) = (x + dx * t, y + dy * t);
            if width > 2.0 {
                self.oval(xx, yy, r, r, color, a);
            } else if dy.abs() > dx.abs() {
                self.span(yy as i32, xx - r, xx + r, color, a);
            } else {
                let iy = yy.floor();
                let frac = yy - iy;
                let ix = xx as i32;
                for (j, f) in [(iy as i32, 1. - frac), (iy as i32 + 1, frac)] {
                    if let Some(p) = self.row(j, ix, ix + 1).first_mut() {
                        over(p, color, (f * width * a as f32).min(a as f32) as u8);
                    }
                }
            }
        }
    }

    fn drift(&mut self, x: i32, y: i32, bins: &[f32]) {
        if y <= 0 {
            return;
        }
        // A full drift can cover hundreds of thousands of pixels. Record one
        // dirty span per scanline of a small strip instead of one per pixel.
        const STRIP: usize = 16;
        for (i, heights) in bins.chunks(STRIP).enumerate() {
            let start = x + (i * STRIP * BIN) as i32;
            let end = (start + (heights.len() * BIN) as i32).min(self.w);
            if start >= self.w {
                break;
            }
            if end <= 0 {
                continue;
            }
            let last = bins
                .get((i + 1) * STRIP)
                .copied()
                .unwrap_or(*heights.last().unwrap());
            let high = heights.iter().copied().fold(last, f32::max);
            if high < 0.2 {
                continue;
            }
            let left = start.max(0);
            let base = y.min(self.h);
            for j in (y - high.ceil() as i32).max(0)..base {
                let offset = j * self.w;
                self.dirty
                    .push((offset + left) as usize..(offset + end) as usize);
            }
            for px in left..end {
                let offset = (px - start) as usize;
                let bin = offset / BIN;
                let frac = (offset % BIN) as f32 / BIN as f32;
                let next = heights.get(bin + 1).copied().unwrap_or(last);
                let h = heights[bin] + (next - heights[bin]) * frac;
                let top = y - h as i32;
                if top > 0 && top <= self.h && h.fract() > 0. {
                    over(
                        &mut self.pixels[((top - 1) * self.w + px) as usize],
                        WHITE,
                        (h.fract() * 255.) as u8,
                    );
                }
                for j in top.max(0)..base {
                    self.pixels[(j * self.w + px) as usize] =
                        0xff000000 | if j == y - 1 { ICE } else { WHITE };
                }
            }
        }
    }

    fn garland(&mut self, x: i32, y: i32, w: i32, time: f32, mode: i32) {
        if w < 80 {
            return;
        }
        let n = (w / 30).clamp(3, 4096);
        let mut prev = None;
        for i in 0..n {
            let offset = 14. + (w - 28) as f32 * i as f32 / (n - 1) as f32;
            let u = x as f32 + offset;
            if u < -42. {
                continue;
            }
            if u > self.w as f32 + 42. {
                break;
            }
            let v = y as f32 + (offset * std::f32::consts::PI / 240.).sin().abs() * 4.;
            if let Some((a, b)) = prev {
                self.line(a, b, u, v, 1.3, DARK, 185);
            }
            prev = Some((u, v));
            let gain = if mode == 1 {
                if (time * 4.2).sin().is_sign_positive() == (i % 2 == 0) {
                    1.
                } else {
                    0.25
                }
            } else {
                0.65 + 0.35 * (time * 5. - i as f32 * 0.65).sin()
            };
            let color = [0xff5066, 0xffd24b, 0x52ed92, 0x5caaff, 0xf380fa][i as usize % 5];
            self.oval(u, v + 2., 7., 7., color, (gain * 55.) as u8);
            self.oval(u, v + 2., 3., 3.7, color, (gain * 255.) as u8);
            self.oval(u - 0.8, v + 1., 1., 1., WHITE, (gain * 205.) as u8);
        }
    }

    fn ball(&mut self, x: f32, y: f32, r: f32, shape: i32) {
        match shape {
            1 => {
                for row in -(r as i32)..=r as i32 {
                    let dx = r.min(1.42 * r - row.abs() as f32);
                    let j = y as i32 + row;
                    self.span(j, x - dx, x + dx, 0x81b9ec, 255);
                    if (row.abs() as f32) < r - 2. {
                        self.span(j, x - dx + 2., x + dx - 2., 0xd7f2ff, 255);
                    }
                }
            }
            2 => {
                self.oval(x, y + 1., r, r, ICE, 255);
                for i in 0..6 {
                    let (dy, dx) = (i as f32 * std::f32::consts::FRAC_PI_3).sin_cos();
                    self.oval(
                        x + dx * r * 0.38,
                        y + dy * r * 0.38,
                        r * 0.68,
                        r * 0.68,
                        WHITE,
                        255,
                    );
                }
            }
            _ => {
                self.oval(x, y, r, r, ICE, 255);
                self.oval(x - r * 0.04, y - r * 0.08, r * 0.93, r * 0.91, WHITE, 255);
            }
        }
        self.oval(x - r * 0.3, y - r * 0.3, r * 0.29, r * 0.19, 0xffffff, 255);
    }

    fn snowman(&mut self, s: &Snowman, ox: f32, oy: f32) {
        let (x, y) = (s.x - ox, s.y - oy);
        if s.broken {
            for (off, r) in [(-0.5, s.r1), (0.5, s.r2), (0., s.r3)] {
                self.oval(
                    x + off * s.r1,
                    y - r * 0.2,
                    r * 0.7,
                    r * 0.35,
                    WHITE,
                    (s.fade * 240.) as u8,
                );
            }
            return;
        }
        self.ball(x, y - s.r1, s.r1, s.shape);
        let mut head = y - 2. * s.r1 - 0.8 * s.r2;
        self.ball(x, head, s.r2, s.shape);
        let mut r = s.r2;
        if s.layers == 3 {
            head -= 0.8 * (s.r2 + s.r3);
            r = s.r3;
            self.ball(x, head, r, s.shape);
        }
        let scarf = [RED, 0x2d98e5, 0x23bf81][s.scarf.rem_euclid(3) as usize];
        let (cx, cy, h) = (x as i32, head as i32, r as i32);
        self.rect(cx - h, cy + 2 * h / 3, h * 2, h / 3, scarf);
        self.rect(cx + h / 3, cy + h, h / 3, h * 2 / 3, scarf);
        self.rect(cx - h, cy - h, h * 2, h / 4, DARK);
        self.rect(cx - 2 * h / 3, cy - 7 * h / 4, 4 * h / 3, h, DARK);
        self.rect(cx - 2 * h / 3, cy - h - h / 5, 4 * h / 3, h / 5, scarf);
        for dx in [-0.35, 0.35] {
            self.oval(x + r * dx, head - r * 0.18, 2., 2., DARK, 255);
        }
        for i in 0..5 {
            self.rect(cx, cy + i, (h * (3 - (i - 2).abs()) / 3).max(1), 1, ORANGE);
        }
    }

    fn plow(&mut self, x: i32, y: i32, dir: i32, phase: f32, kind: i32, image: &Image) {
        let pos = |n: i32| x + n * dir;
        let left = |n: i32, w: i32| pos(n).min(pos(n + w));
        let dark = 0x20293b;
        let metal = 0x8ba9c9;
        let glass = 0xace1fa;
        match kind {
            4 if image.pixels.is_some() => {
                let sprite = image.pixels.as_ref().unwrap();
                for (i, j, p) in sprite.enumerate_pixels() {
                    let dx = pos(i as i32 - sprite.width() as i32 / 2);
                    let dy = y - 2 - sprite.height() as i32 + j as i32;
                    if let Some(dst) = self.row(dy, dx, dx + 1).first_mut() {
                        over(dst, u32::from_be_bytes([0, p[0], p[1], p[2]]), p[3]);
                    }
                }
            }
            3 => {
                let bob = (3. * phase.sin().abs()) as i32;
                let fy = (y - bob) as f32;
                for i in [-1, 1] {
                    self.oval(
                        pos(3 + 7 * i) as f32,
                        (y - 3) as f32 + (phase.sin() * i as f32).min(0.) * 4.,
                        7.,
                        3.,
                        ORANGE,
                        255,
                    );
                }
                self.oval(x as f32, fy - 24., 15., 21., dark, 255);
                self.oval(pos(4) as f32, fy - 23., 10., 15., WHITE, 255);
                self.oval(pos(2) as f32, fy - 45., 12., 12., dark, 255);
                self.oval(pos(6) as f32, fy - 47., 2., 2., WHITE, 255);
                self.oval(pos(14) as f32, fy - 43., 6., 2.8, ORANGE, 255);
                self.rect(left(-10, 22), y - 38 - bob, 22, 5, RED);
                self.line(
                    pos(5) as f32,
                    fy - 26.,
                    pos(38) as f32,
                    y as f32 - 9.,
                    3.,
                    metal,
                    255,
                );
            }
            2 => {
                self.rect(left(-34, 42), y - 14, 42, 12, dark);
                self.rect(left(12, 24), y - 6, 24, 4, dark);
                self.rect(left(21, 5), y - 16, 5, 10, metal);
                self.oval(x as f32, y as f32 - 21., 31., 11., 0x2773e6, 255);
                self.rect(left(4, 14), y - 38, 14, 12, glass);
                self.rect(left(-28, 21), y - 32, 21, 5, dark);
                self.rect(left(22, 6), y - 24, 6, 5, 0xffd257);
            }
            _ => {
                let paint = if kind == 1 { 0x328256 } else { 0xea5534 };
                self.rect(left(-32, 30), y - 52, 30, 34, paint);
                self.rect(left(-30, 56), y - 35, 56, 19, paint);
                self.rect(left(-26, 18), y - 47, 18, 16, glass);
                self.rect(left(12, 5), y - 50, 5, 15, dark);
                self.rect(left(21, 5), y - 32, 5, 6, 0xffdf74);
                self.rect(left(-34, 34), y - 55, 34, 4, WHITE);
                for (mid, r) in [(-18, 14), (16, 9)] {
                    let (cx, cy, rad) = (pos(mid) as f32, (y - r) as f32, r as f32);
                    self.oval(cx, cy, rad, rad, dark, 255);
                    self.oval(cx, cy, rad * 0.57, rad * 0.57, metal, 255);
                    self.oval(
                        cx + dir as f32 * phase.cos() * 3.,
                        cy + phase.sin() * 3.,
                        2.,
                        2.,
                        dark,
                        255,
                    );
                }
                self.rect(left(24, 16), y - 17, 16, 5, metal);
            }
        }
        self.rect(left(34, 9), y - 26, 9, 25, metal);
        self.rect(left(34, 11), y - 26, 11, 3, WHITE);
        self.rect(left(34, 12), y - 4, 12, 4, DARK);
    }

    fn window(&mut self, x: i32, y: i32, w: i32, h: i32, t: f32) {
        self.rect(x - 4, y - 4, w + 8, h + 8, 0x462e2a);
        self.rect(x, y, w, h, 0xffbc47);
        self.rect(x, y, w, h / 2, 0xffd871);
        self.rect(x + w / 2 - 2, y, 4, h, 0x77523c);
        self.rect(x, y + h / 2 - 2, w, 4, 0x77523c);
        self.rect(x - 6, y + h, w + 12, 5, WHITE);
        self.oval(
            (x + w / 2) as f32,
            (y + h / 2) as f32,
            w as f32 * 0.9,
            h as f32 * 0.85,
            0xffda73,
            (37. + 16. * (t * 4.5).sin()) as u8,
        );
    }

    fn cabin(&mut self, y: i32, e: &Engine) {
        let x = self.w / 2;
        for (i, p) in [12, 22, 30, 72, 80, 89].into_iter().enumerate() {
            let tx = self.w * p / 100;
            let size = if i % 2 == 0 { 52 } else { 40 };
            self.rect(tx - 5, y - 25, 10, 30, 0x473431);
            for tier in 0..3 {
                let base = y - tier * size * 2 / 3;
                for j in 0..size {
                    let dx = j * (5 - tier) / 5;
                    self.rect(
                        tx - dx,
                        base - size + j,
                        dx * 2 + 1,
                        1,
                        if j < size / 4 { WHITE } else { 0x183d4b },
                    );
                }
            }
        }
        let y = y + 8;
        self.rect(x + 48, y - 190, 28, 75, 0x53332a);
        self.rect(x + 44, y - 194, 36, 6, WHITE);
        for p in &e.smoke {
            self.oval(
                (x + 62) as f32 + p.x,
                (y - 194) as f32 + p.y,
                p.radius,
                p.radius,
                WHITE,
                (p.alpha * 225.) as u8,
            );
        }
        self.rect(x - 120, y - 125, 240, 125, 0x85482d);
        for i in 0..10 {
            self.rect(x - 120, y - 125 + i * 12, 240, 3, 0x663827);
        }
        self.rect(x - 19, y - 68, 38, 68, 0x452a29);
        self.oval(x as f32 + 12., y as f32 - 29., 3., 3., ORANGE, 255);
        for dx in [-90, 38] {
            self.window(x + dx, y - 82, 52, 46, e.time);
        }
        for i in -149i32..=149 {
            let roof = y - 205 + i.abs() * 86 / 149;
            self.rect(x + i, roof, 1, y - 116 - roof, 0x4c302d);
            self.rect(x + i, roof - 4, 1, 10, WHITE);
        }
        self.garland(x - 120, y - 116, 240, e.time, 1);
    }

    fn porch(&mut self, y: i32, time: f32) {
        let (x, w, h) = (
            self.w * 58 / 100,
            self.w * 34 / 100,
            (self.h * 38 / 100).max(190),
        );
        let wood = 0x5b382c;
        self.rect(x, y - h, w, h, 0x79503d);
        for i in (0..h).step_by(18) {
            self.rect(x, y - h + i, w, 3, wood);
        }
        for off in [18, w - 34] {
            self.rect(x + off, y - h, 16, h, wood);
        }
        self.rect(x - 16, y - h - 14, w + 32, 18, WHITE);
        self.window(x + 60, y - h + 54, 90, h - 144, time);
        self.oval(
            (x + 26) as f32,
            (y - h + 45) as f32,
            13.,
            18.,
            0xffca66,
            255,
        );
        self.oval(
            (x + 26) as f32,
            (y - h + 45) as f32,
            26.,
            32.,
            0xffdf6c,
            (48. + 16. * (time * 4.5).sin()) as u8,
        );
        for i in (34..w - 34).step_by(25) {
            self.rect(x + i, y - 56, 9, 56, wood);
        }
        self.rect(x + 18, y - 68, w - 36, 12, wood);
        self.rect(x + 16, y - 72, w - 32, 6, WHITE);
        self.garland(x, y - h + 10, w, time, 2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drawing_clips_and_clears() {
        let mut pixels = [0; 160 * 90];
        let mut dirty = vec![];
        let mut c = Canvas {
            w: 160,
            h: 90,
            pixels: &mut pixels,
            dirty: &mut dirty,
        };
        c.oval(0., 0., 4., 4., 0xff0000, 128);
        assert_eq!(c.pixels[0], 0x80800000);
        c.rect(0, 20, 100, 2, WHITE);
        c.occlude(-20, 5, 50, 21);
        assert_eq!(c.pixels[20 * 160 + 49], 0);
        assert_ne!(c.pixels[20 * 160 + 50], 0);
        assert_ne!(c.pixels[21 * 160 + 49], 0);
        c.garland(-50, 1, 300, 0., 1);
        c.drift(-3, 90, &[1., 2., 4.]);
        c.drift(3, 110, &[75.; 80]);
        assert!(c.dirty.len() < 1500);
        c.cabin(90, &Engine::new(vec![]));
        c.porch(90, 1.);
        for r in dirty {
            pixels[r].fill(0);
        }
        assert!(pixels.iter().all(|v| *v == 0));
    }
}
