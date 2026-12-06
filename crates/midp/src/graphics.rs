use std::any::Any;
use superj2me_vm::heap::NativePayload;
use superj2me_vm::value::ObjectId;
use crate::font_bitmap::{CHAR_H, CHAR_W, glyph_5x7};

// MIDP Graphics anchor constants
pub const HCENTER: i32 = 1;
pub const VCENTER: i32 = 2;
pub const LEFT: i32 = 4;
pub const RIGHT: i32 = 8;
pub const TOP: i32 = 16;
pub const BOTTOM: i32 = 32;
pub const BASELINE: i32 = 64;

// MIDP Sprite transform constants
pub const TRANS_NONE: i32 = 0;
pub const TRANS_MIRROR_ROT180: i32 = 1;
pub const TRANS_MIRROR: i32 = 2;
pub const TRANS_ROT180: i32 = 3;
pub const TRANS_MIRROR_ROT270: i32 = 4;
pub const TRANS_ROT90: i32 = 5;
pub const TRANS_ROT270: i32 = 6;
pub const TRANS_MIRROR_ROT90: i32 = 7;

#[derive(Debug, Clone)]
pub struct ImageBuffer {
    pub width: u32,
    pub height: u32,
    /// ARGB8888 (`0xAARRGGBB`).
    pub pixels: Vec<u32>,
    pub mutable: bool,
}

impl ImageBuffer {
    pub fn new(width: u32, height: u32, fill: u32, mutable: bool) -> Self {
        Self {
            width,
            height,
            pixels: vec![fill; (width * height) as usize],
            mutable,
        }
    }

    pub fn from_encoded_bytes(bytes: &[u8]) -> Result<Self, String> {
        let dyn_img = image::load_from_memory(bytes)
            .map_err(|e| format!("image decode failed: {e}"))?;
        let rgba = dyn_img.to_rgba8();
        let (w, h) = rgba.dimensions();
        let mut pixels = Vec::with_capacity((w * h) as usize);
        for chunk in rgba.as_raw().chunks_exact(4) {
            let argb = ((chunk[3] as u32) << 24)
                | ((chunk[0] as u32) << 16)
                | ((chunk[1] as u32) << 8)
                | (chunk[2] as u32);
            pixels.push(argb);
        }
        Ok(Self {
            width: w,
            height: h,
            pixels,
            mutable: false,
        })
    }
}

impl NativePayload for ImageBuffer {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphicsTarget {
    Screen,
    Image(ObjectId),
}

#[derive(Debug, Clone)]
pub struct GraphicsContext {
    pub target: GraphicsTarget,
    /// Current ARGB color (`0xAARRGGBB`, opaque by default `0xFF000000`).
    pub color: u32,
    pub translate_x: i32,
    pub translate_y: i32,
    pub clip_x: i32,
    pub clip_y: i32,
    pub clip_w: i32,
    pub clip_h: i32,
    pub font_id: Option<ObjectId>,
}

impl GraphicsContext {
    pub fn new(target: GraphicsTarget, width: u32, height: u32) -> Self {
        Self {
            target,
            color: 0xFF00_0000,
            translate_x: 0,
            translate_y: 0,
            clip_x: 0,
            clip_y: 0,
            clip_w: width as i32,
            clip_h: height as i32,
            font_id: None,
        }
    }

    pub fn clip_rect(&mut self, x: i32, y: i32, w: i32, h: i32) {
        let nx = x + self.translate_x;
        let ny = y + self.translate_y;
        let x1 = self.clip_x.max(nx);
        let y1 = self.clip_y.max(ny);
        let x2 = (self.clip_x + self.clip_w).min(nx + w);
        let y2 = (self.clip_y + self.clip_h).min(ny + h);
        self.clip_x = x1;
        self.clip_y = y1;
        self.clip_w = (x2 - x1).max(0);
        self.clip_h = (y2 - y1).max(0);
    }

    pub fn set_clip(&mut self, x: i32, y: i32, w: i32, h: i32) {
        self.clip_x = x + self.translate_x;
        self.clip_y = y + self.translate_y;
        self.clip_w = w.max(0);
        self.clip_h = h.max(0);
    }
}

impl NativePayload for GraphicsContext {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
    fn trace(&self, out: &mut Vec<ObjectId>) {
        if let GraphicsTarget::Image(id) = self.target {
            out.push(id);
        }
        if let Some(f) = self.font_id {
            out.push(f);
        }
    }
}

#[inline]
pub fn blend_pixel(dst: u32, src: u32) -> u32 {
    let sa = (src >> 24) & 0xFF;
    if sa == 0 {
        return dst;
    }
    if sa == 255 {
        return src;
    }
    let inv = 255 - sa;
    let sr = (src >> 16) & 0xFF;
    let sg = (src >> 8) & 0xFF;
    let sb = src & 0xFF;
    let dr = (dst >> 16) & 0xFF;
    let dg = (dst >> 8) & 0xFF;
    let db = dst & 0xFF;
    let r = (sr * sa + dr * inv) / 255;
    let g = (sg * sa + dg * inv) / 255;
    let b = (sb * sa + db * inv) / 255;
    0xFF00_0000 | (r << 16) | (g << 8) | b
}

pub struct Surface<'a> {
    pub width: i32,
    pub height: i32,
    pub pixels: &'a mut [u32],
}

impl<'a> Surface<'a> {
    #[inline]
    pub fn put_pixel(&mut self, g: &GraphicsContext, x: i32, y: i32, argb: u32) {
        if x < g.clip_x
            || y < g.clip_y
            || x >= g.clip_x + g.clip_w
            || y >= g.clip_y + g.clip_h
            || x < 0
            || y < 0
            || x >= self.width
            || y >= self.height
        {
            return;
        }
        let idx = (y * self.width + x) as usize;
        self.pixels[idx] = blend_pixel(self.pixels[idx], argb);
    }

    pub fn fill_rect(&mut self, g: &GraphicsContext, x: i32, y: i32, w: i32, h: i32) {
        if w <= 0 || h <= 0 {
            return;
        }
        let x0 = (x + g.translate_x).max(g.clip_x).max(0);
        let y0 = (y + g.translate_y).max(g.clip_y).max(0);
        let x1 = (x + g.translate_x + w)
            .min(g.clip_x + g.clip_w)
            .min(self.width);
        let y1 = (y + g.translate_y + h)
            .min(g.clip_y + g.clip_h)
            .min(self.height);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let color = g.color;
        let opaque = (color >> 24) == 0xFF;
        for py in y0..y1 {
            let row = (py * self.width) as usize;
            if opaque {
                self.pixels[row + x0 as usize..row + x1 as usize].fill(color);
            } else {
                for px in x0..x1 {
                    let idx = row + px as usize;
                    self.pixels[idx] = blend_pixel(self.pixels[idx], color);
                }
            }
        }
    }

    pub fn draw_rect(&mut self, g: &GraphicsContext, x: i32, y: i32, w: i32, h: i32) {
        if w < 0 || h < 0 {
            return;
        }
        self.draw_line(g, x, y, x + w, y);
        self.draw_line(g, x, y + h, x + w, y + h);
        self.draw_line(g, x, y, x, y + h);
        self.draw_line(g, x + w, y, x + w, y + h);
    }

    pub fn draw_line(&mut self, g: &GraphicsContext, x1: i32, y1: i32, x2: i32, y2: i32) {
        let mut x0 = x1 + g.translate_x;
        let mut y0 = y1 + g.translate_y;
        let tx = x2 + g.translate_x;
        let ty = y2 + g.translate_y;
        let dx = (tx - x0).abs();
        let sx = if x0 < tx { 1 } else { -1 };
        let dy = -(ty - y0).abs();
        let sy = if y0 < ty { 1 } else { -1 };
        let mut err = dx + dy;
        loop {
            self.put_pixel(g, x0, y0, g.color);
            if x0 == tx && y0 == ty {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x0 += sx;
            }
            if e2 <= dx {
                err += dx;
                y0 += sy;
            }
        }
    }

    pub fn fill_triangle(
        &mut self,
        g: &GraphicsContext,
        x1: i32,
        y1: i32,
        x2: i32,
        y2: i32,
        x3: i32,
        y3: i32,
    ) {
        let (ax, ay) = (x1 + g.translate_x, y1 + g.translate_y);
        let (bx, by) = (x2 + g.translate_x, y2 + g.translate_y);
        let (cx, cy) = (x3 + g.translate_x, y3 + g.translate_y);
        let min_x = ax.min(bx).min(cx).max(g.clip_x).max(0);
        let max_x = ax.max(bx).max(cx).min(g.clip_x + g.clip_w - 1).min(self.width - 1);
        let min_y = ay.min(by).min(cy).max(g.clip_y).max(0);
        let max_y = ay.max(by).max(cy).min(g.clip_y + g.clip_h - 1).min(self.height - 1);

        let edge = |x0: i32, y0: i32, x1: i32, y1: i32, px: i32, py: i32| -> i64 {
            (px - x0) as i64 * (y1 - y0) as i64 - (py - y0) as i64 * (x1 - x0) as i64
        };
        for py in min_y..=max_y {
            for px in min_x..=max_x {
                let w0 = edge(bx, by, cx, cy, px, py);
                let w1 = edge(cx, cy, ax, ay, px, py);
                let w2 = edge(ax, ay, bx, by, px, py);
                if (w0 >= 0 && w1 >= 0 && w2 >= 0) || (w0 <= 0 && w1 <= 0 && w2 <= 0) {
                    self.put_pixel(g, px, py, g.color);
                }
            }
        }
    }

    pub fn draw_region(
        &mut self,
        g: &GraphicsContext,
        src: &ImageBuffer,
        x_src: i32,
        y_src: i32,
        w: i32,
        h: i32,
        transform: i32,
        x_dst: i32,
        y_dst: i32,
        anchor: i32,
    ) {
        if w <= 0 || h <= 0 {
            return;
        }
        let swap_wh = matches!(
            transform,
            TRANS_ROT90 | TRANS_ROT270 | TRANS_MIRROR_ROT90 | TRANS_MIRROR_ROT270
        );
        let (dst_w, dst_h) = if swap_wh { (h, w) } else { (w, h) };
        let (ax, ay) = apply_anchor(x_dst, y_dst, dst_w, dst_h, anchor);
        let base_x = ax + g.translate_x;
        let base_y = ay + g.translate_y;

        for dy in 0..dst_h {
            let py = base_y + dy;
            if py < g.clip_y || py >= g.clip_y + g.clip_h || py < 0 || py >= self.height {
                continue;
            }
            for dx in 0..dst_w {
                let px = base_x + dx;
                if px < g.clip_x || px >= g.clip_x + g.clip_w || px < 0 || px >= self.width {
                    continue;
                }
                let (sx, sy) = match transform {
                    TRANS_NONE => (dx, dy),
                    TRANS_MIRROR => (w - 1 - dx, dy),
                    TRANS_MIRROR_ROT180 => (dx, h - 1 - dy),
                    TRANS_ROT180 => (w - 1 - dx, h - 1 - dy),
                    TRANS_ROT90 => (dy, h - 1 - dx),
                    TRANS_ROT270 => (w - 1 - dy, dx),
                    TRANS_MIRROR_ROT270 => (dy, dx),
                    TRANS_MIRROR_ROT90 => (w - 1 - dy, h - 1 - dx),
                    _ => (dx, dy),
                };
                let src_x = x_src + sx;
                let src_y = y_src + sy;
                if src_x >= 0
                    && src_y >= 0
                    && (src_x as u32) < src.width
                    && (src_y as u32) < src.height
                {
                    let argb = src.pixels[(src_y as u32 * src.width + src_x as u32) as usize];
                    let idx = (py * self.width + px) as usize;
                    self.pixels[idx] = blend_pixel(self.pixels[idx], argb);
                }
            }
        }
    }

    pub fn draw_rgb(
        &mut self,
        g: &GraphicsContext,
        rgb: &[i32],
        offset: i32,
        scanlength: i32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        process_alpha: bool,
    ) {
        let base_x = x + g.translate_x;
        let base_y = y + g.translate_y;
        for row in 0..h {
            let py = base_y + row;
            if py < g.clip_y || py >= g.clip_y + g.clip_h || py < 0 || py >= self.height {
                continue;
            }
            for col in 0..w {
                let px = base_x + col;
                if px < g.clip_x || px >= g.clip_x + g.clip_w || px < 0 || px >= self.width {
                    continue;
                }
                let src_idx = offset + row * scanlength + col;
                if src_idx >= 0 && (src_idx as usize) < rgb.len() {
                    let mut argb = rgb[src_idx as usize] as u32;
                    if !process_alpha {
                        argb |= 0xFF00_0000;
                    }
                    let dst_idx = (py * self.width + px) as usize;
                    self.pixels[dst_idx] = blend_pixel(self.pixels[dst_idx], argb);
                }
            }
        }
    }

    pub fn draw_string(&mut self, g: &GraphicsContext, text: &str, x: i32, y: i32, anchor: i32) {
        let total_w = text.chars().count() as i32 * CHAR_W;
        let (ax, ay) = apply_anchor(x, y, total_w, CHAR_H, anchor);
        let mut cursor_x = ax + g.translate_x;
        let base_y = ay + g.translate_y + 1;

        for ch in text.chars() {
            let rows = glyph_5x7(ch);
            for (ry, &bits) in rows.iter().enumerate() {
                for rx in 0..5 {
                    if (bits & (1 << (4 - rx))) != 0 {
                        self.put_pixel(g, cursor_x + rx, base_y + ry as i32, g.color);
                    }
                }
            }
            cursor_x += CHAR_W;
        }
    }
}

pub fn apply_anchor(x: i32, y: i32, w: i32, h: i32, anchor: i32) -> (i32, i32) {
    let ax = if (anchor & RIGHT) != 0 {
        x - w
    } else if (anchor & HCENTER) != 0 {
        x - w / 2
    } else {
        x
    };
    let ay = if (anchor & BOTTOM) != 0 {
        y - h
    } else if (anchor & BASELINE) != 0 {
        y - h + 2
    } else if (anchor & VCENTER) != 0 {
        y - h / 2
    } else {
        y
    };
    (ax, ay)
}
