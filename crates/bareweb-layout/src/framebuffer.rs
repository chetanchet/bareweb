//! Minimal CPU-only RGBA8 software framebuffer, primitive rasterizer,
//! browser chrome bar helper, PPM (P6) encoder, and pure-Rust PNG encoder
//! (zlib stored DEFLATE blocks + Adler-32 + CRC-32, zero external crates).

use bareweb_dom::Color;

use crate::font::{self, GLYPH_HEIGHT, GLYPH_WIDTH};

/// Height in pixels of the minimal browser chrome bar rendered by [`draw_chrome_bar`].
pub const CHROME_BAR_HEIGHT: u32 = 34;

/// Software RGBA8 framebuffer (`width * height * 4` bytes, row-major).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Framebuffer {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl Framebuffer {
    /// Allocate a new framebuffer filled with opaque white.
    pub fn new(width: u32, height: u32) -> Self {
        let len = (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4))
            .expect("framebuffer dimensions overflow usize");
        Self {
            width,
            height,
            pixels: vec![0xFF; len],
        }
    }

    /// Fill the entire framebuffer with `color` (direct overwrite, no blending).
    pub fn clear(&mut self, color: Color) {
        for px in self.pixels.chunks_exact_mut(4) {
            px[0] = color.r;
            px[1] = color.g;
            px[2] = color.b;
            px[3] = color.a;
        }
    }

    /// Read a pixel at `(x, y)` if in bounds.
    #[inline]
    pub fn get_pixel(&self, x: i32, y: i32) -> Option<Color> {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return None;
        }
        let idx = ((y as usize) * (self.width as usize) + (x as usize)) * 4;
        Some(Color {
            r: self.pixels[idx],
            g: self.pixels[idx + 1],
            b: self.pixels[idx + 2],
            a: self.pixels[idx + 3],
        })
    }

    /// Write a single pixel at `(x, y)` with standard Porter-Duff source-over alpha blending
    /// and strict bounds clipping.
    #[inline]
    pub fn set_pixel(&mut self, x: i32, y: i32, color: Color) {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return;
        }
        if color.a == 0 {
            return;
        }
        let idx = ((y as usize) * (self.width as usize) + (x as usize)) * 4;
        if color.a == 255 {
            self.pixels[idx] = color.r;
            self.pixels[idx + 1] = color.g;
            self.pixels[idx + 2] = color.b;
            self.pixels[idx + 3] = 255;
            return;
        }

        // Source-over blending using integer math (rounded).
        let sa = color.a as u32;
        let inv_sa = 255 - sa;
        let da = self.pixels[idx + 3] as u32;

        let out_a = sa + (da * inv_sa + 127) / 255;
        if out_a == 0 {
            self.pixels[idx] = 0;
            self.pixels[idx + 1] = 0;
            self.pixels[idx + 2] = 0;
            self.pixels[idx + 3] = 0;
            return;
        }

        let blend = |sc: u8, dc: u8| -> u8 {
            let num = (sc as u32) * sa * 255 + (dc as u32) * da * inv_sa;
            let den = out_a * 255;
            ((num + den / 2) / den).min(255) as u8
        };

        self.pixels[idx] = blend(color.r, self.pixels[idx]);
        self.pixels[idx + 1] = blend(color.g, self.pixels[idx + 1]);
        self.pixels[idx + 2] = blend(color.b, self.pixels[idx + 2]);
        self.pixels[idx + 3] = out_a.min(255) as u8;
    }

    /// Fill an axis-aligned rectangle clipped to the framebuffer bounds.
    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, color: Color) {
        if w <= 0 || h <= 0 || color.a == 0 {
            return;
        }
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = x.saturating_add(w).min(self.width as i32);
        let y1 = y.saturating_add(h).min(self.height as i32);
        if x0 >= x1 || y0 >= y1 {
            return;
        }

        if color.a == 255 {
            let w_usize = self.width as usize;
            for py in y0..y1 {
                let row_start = (py as usize) * w_usize;
                for px in x0..x1 {
                    let idx = (row_start + px as usize) * 4;
                    self.pixels[idx] = color.r;
                    self.pixels[idx + 1] = color.g;
                    self.pixels[idx + 2] = color.b;
                    self.pixels[idx + 3] = 255;
                }
            }
        } else {
            for py in y0..y1 {
                for px in x0..x1 {
                    self.set_pixel(px, py, color);
                }
            }
        }
    }

    /// Draw a 1px (or thicker via `thickness`) rectangle outline inside `(x, y, w, h)`.
    pub fn draw_rect_outline(&mut self, x: i32, y: i32, w: i32, h: i32, color: Color) {
        if w <= 0 || h <= 0 || color.a == 0 {
            return;
        }
        // Top & bottom edges
        self.fill_rect(x, y, w, 1, color);
        if h > 1 {
            self.fill_rect(x, y.saturating_add(h - 1), w, 1, color);
        }
        // Left & right edges (avoid double-blending corners)
        if h > 2 {
            self.fill_rect(x, y.saturating_add(1), 1, h - 2, color);
            if w > 1 {
                self.fill_rect(x.saturating_add(w - 1), y.saturating_add(1), 1, h - 2, color);
            }
        }
    }

    /// Draw a line from `(x0, y0)` to `(x1, y1)` using Bresenham's algorithm.
    pub fn draw_line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, color: Color) {
        if color.a == 0 {
            return;
        }
        let mut x0 = x0 as i64;
        let mut y0 = y0 as i64;
        let x1 = x1 as i64;
        let y1 = y1 as i64;

        let dx = (x1 - x0).abs();
        let dy = -(y1 - y0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;

        loop {
            if x0 >= i32::MIN as i64
                && x0 <= i32::MAX as i64
                && y0 >= i32::MIN as i64
                && y0 <= i32::MAX as i64
            {
                self.set_pixel(x0 as i32, y0 as i32, color);
            }
            if x0 == x1 && y0 == y1 {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                if x0 == x1 {
                    break;
                }
                err += dy;
                x0 += sx;
            }
            if e2 <= dx {
                if y0 == y1 {
                    break;
                }
                err += dx;
                y0 += sy;
            }
        }
    }

    /// Draw ASCII text using the built-in 8x16 bitmap font scaled by integer factor `scale` (>= 1).
    pub fn draw_text(&mut self, x: i32, y: i32, text: &str, color: Color, scale: u32) {
        self.draw_text_styled(x, y, text, color, scale, false, false);
    }

    /// Draw text with optional faux-bold (1px horizontal thicken) and underline.
    pub fn draw_text_styled(
        &mut self,
        x: i32,
        y: i32,
        text: &str,
        color: Color,
        scale: u32,
        bold: bool,
        underline: bool,
    ) {
        self.draw_text_ex(
            x,
            y,
            text,
            color,
            crate::metrics::FontSpec::bitmap(scale, bold),
            underline,
        );
    }

    /// Draw text using the active font backend (bitmap, or FreeType with `--features visual`).
    pub fn draw_text_ex(
        &mut self,
        x: i32,
        y: i32,
        text: &str,
        color: Color,
        spec: crate::metrics::FontSpec,
        underline: bool,
    ) {
        #[cfg(feature = "visual")]
        {
            if crate::visual::draw_text(self, x, y, text, color, spec, underline) {
                return;
            }
        }
        self.draw_bitmap_text(x, y, text, color, spec.scale, spec.bold, underline);
    }

    fn draw_bitmap_text(
        &mut self,
        x: i32,
        y: i32,
        text: &str,
        color: Color,
        scale: u32,
        bold: bool,
        underline: bool,
    ) {
        if color.a == 0 || text.is_empty() {
            return;
        }
        let s = scale.max(1) as i32;
        let advance = (GLYPH_WIDTH as i32) * s;
        let line_height = (GLYPH_HEIGHT as i32) * s;
        let mut cx = x;
        let mut cy = y;
        let mut line_start_x = x;

        for ch in text.chars() {
            if ch == '\n' {
                if underline && cx > line_start_x {
                    let uy = cy.saturating_add(13 * s);
                    self.fill_rect(line_start_x, uy, cx - line_start_x, s, color);
                }
                cx = x;
                line_start_x = x;
                cy = cy.saturating_add(line_height);
                continue;
            }
            if ch == '\r' {
                continue;
            }

            // Skip glyphs entirely off-screen horizontally/vertically for speed.
            if cx < self.width as i32
                && cx.saturating_add(advance) > 0
                && cy < self.height as i32
                && cy.saturating_add(line_height) > 0
            {
                let bitmap = font::glyph(ch);
                for (row, &bits) in bitmap.iter().enumerate() {
                    if bits == 0 {
                        continue;
                    }
                    let py = cy.saturating_add((row as i32) * s);
                    for col in 0..GLYPH_WIDTH {
                        if (bits & (0x80 >> col)) != 0 {
                            let px = cx.saturating_add((col as i32) * s);
                            if s == 1 {
                                self.set_pixel(px, py, color);
                                if bold {
                                    self.set_pixel(px.saturating_add(1), py, color);
                                }
                            } else {
                                let w = if bold { s + 1 } else { s };
                                self.fill_rect(px, py, w, s, color);
                            }
                        }
                    }
                }
            }

            cx = cx.saturating_add(advance);
        }

        if underline && cx > line_start_x {
            let uy = cy.saturating_add(13 * s);
            self.fill_rect(line_start_x, uy, cx - line_start_x, s, color);
        }
    }

    /// Encode the framebuffer as a binary PPM (P6) RGB image.
    /// Alpha is dropped (or already composited against the background color).
    pub fn to_ppm(&self) -> Vec<u8> {
        let header = format!("P6\n{} {}\n255\n", self.width, self.height);
        let rgb_len = (self.width as usize) * (self.height as usize) * 3;
        let mut out = Vec::with_capacity(header.len() + rgb_len);
        out.extend_from_slice(header.as_bytes());
        for px in self.pixels.chunks_exact(4) {
            out.push(px[0]);
            out.push(px[1]);
            out.push(px[2]);
        }
        out
    }

    /// Encode the framebuffer as a valid RGBA8 PNG image using stored (uncompressed)
    /// DEFLATE blocks inside a zlib stream. Zero external dependencies.
    pub fn to_png(&self) -> Vec<u8> {
        // 8-byte PNG signature
        const SIGNATURE: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];

        let row_bytes = (self.width as usize) * 4;
        let raw_len = (self.height as usize) * (1 + row_bytes);

        // Build filtered scanlines (filter type 0 = None for every row).
        let mut raw = Vec::with_capacity(raw_len);
        for y in 0..(self.height as usize) {
            raw.push(0); // Filter: None
            let start = y * row_bytes;
            raw.extend_from_slice(&self.pixels[start..start + row_bytes]);
        }

        let zlib = zlib_store(&raw);

        // Estimate output size: sig + IHDR(25) + IDAT(12 + zlib) + IEND(12)
        let mut out = Vec::with_capacity(8 + 25 + 12 + zlib.len() + 12);
        out.extend_from_slice(&SIGNATURE);

        // IHDR chunk
        let mut ihdr = [0u8; 13];
        ihdr[0..4].copy_from_slice(&self.width.to_be_bytes());
        ihdr[4..8].copy_from_slice(&self.height.to_be_bytes());
        ihdr[8] = 8; // bit depth: 8
        ihdr[9] = 6; // color type: 6 (RGBA)
        ihdr[10] = 0; // compression: deflate
        ihdr[11] = 0; // filter: adaptive (0)
        ihdr[12] = 0; // interlace: none
        write_png_chunk(&mut out, b"IHDR", &ihdr);

        // IDAT chunk
        write_png_chunk(&mut out, b"IDAT", &zlib);

        // IEND chunk
        write_png_chunk(&mut out, b"IEND", &[]);

        out
    }
}

/// Draw a minimal, high-contrast browser chrome bar at the top of `fb`.
/// Shows the URL field on the left and status / blocked-tracker badge on the right.
pub fn draw_chrome_bar(fb: &mut Framebuffer, url: &str, status: &str, blocked_count: usize) {
    let w = fb.width as i32;
    let bar_h = CHROME_BAR_HEIGHT as i32;

    // Background & bottom divider
    let bar_bg = Color { r: 240, g: 242, b: 245, a: 255 };
    let border = Color { r: 196, g: 202, b: 210, a: 255 };
    let field_bg = Color { r: 255, g: 255, b: 255, a: 255 };
    let text_fg = Color { r: 30, g: 34, b: 40, a: 255 };
    let muted_fg = Color { r: 90, g: 98, b: 110, a: 255 };
    let shield_bg = if blocked_count > 0 {
        Color { r: 22, g: 120, b: 68, a: 255 }
    } else {
        Color { r: 110, g: 118, b: 130, a: 255 }
    };
    let shield_fg = Color { r: 255, g: 255, b: 255, a: 255 };

    fb.fill_rect(0, 0, w, bar_h, bar_bg);
    fb.fill_rect(0, bar_h - 1, w, 1, border);

    // Shield badge on the far right: "[blk:N]"
    let badge_text = format!("blk:{}", blocked_count);
    let badge_pad = 6;
    let badge_w = (badge_text.len() as i32) * (GLYPH_WIDTH as i32) + badge_pad * 2;
    let badge_x = (w - badge_w - 8).max(8);
    let badge_y = 6;
    let badge_h = 22;
    fb.fill_rect(badge_x, badge_y, badge_w, badge_h, shield_bg);
    fb.draw_text(badge_x + badge_pad, badge_y + 3, &badge_text, shield_fg, 1);

    // Status text to the left of the badge
    let status_trimmed = status.trim();
    let status_w = if status_trimmed.is_empty() {
        0
    } else {
        ((status_trimmed.len().min(20) as i32) * (GLYPH_WIDTH as i32)) + 10
    };
    let status_x = (badge_x - status_w).max(8);
    if !status_trimmed.is_empty() && status_x > 120 {
        let shown: String = status_trimmed.chars().take(20).collect();
        fb.draw_text(status_x, badge_y + 3, &shown, muted_fg, 1);
    }

    // URL input box
    let url_x = 8;
    let url_right = if !status_trimmed.is_empty() && status_x > 120 {
        status_x - 8
    } else {
        badge_x - 8
    };
    let url_w = (url_right - url_x).max(0);
    if url_w > 16 {
        fb.fill_rect(url_x, badge_y, url_w, badge_h, field_bg);
        fb.draw_rect_outline(url_x, badge_y, url_w, badge_h, border);
        let max_chars = ((url_w - 12) / (GLYPH_WIDTH as i32)).max(0) as usize;
        let display_url = truncate_with_ellipsis(url, max_chars);
        fb.draw_text(url_x + 6, badge_y + 3, &display_url, text_fg, 1);
    }
}

fn truncate_with_ellipsis(s: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let count = s.chars().count();
    if count <= max_chars {
        return s.to_string();
    }
    if max_chars <= 3 {
        return s.chars().take(max_chars).collect();
    }
    let mut out: String = s.chars().take(max_chars - 3).collect();
    out.push_str("...");
    out
}

/// Write a PNG chunk: 4-byte BE length + 4-byte type + data + 4-byte BE CRC32(type || data).
fn write_png_chunk(out: &mut Vec<u8>, chunk_type: &[u8; 4], data: &[u8]) {
    let len = data.len() as u32;
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(chunk_type);
    out.extend_from_slice(data);

    let mut crc = crc32_update(0xFFFF_FFFF, chunk_type);
    crc = crc32_update(crc, data);
    crc ^= 0xFFFF_FFFF;
    out.extend_from_slice(&crc.to_be_bytes());
}

/// IEEE 802.3 CRC-32 update (polynomial 0xEDB88320, reflected).
pub(crate) fn crc32_update(mut crc: u32, bytes: &[u8]) -> u32 {
    for &b in bytes {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    crc
}

/// Compute full IEEE 802.3 CRC-32 checksum.
#[cfg(test)]
pub(crate) fn crc32(bytes: &[u8]) -> u32 {
    crc32_update(0xFFFF_FFFF, bytes) ^ 0xFFFF_FFFF
}

/// Compute zlib Adler-32 checksum (mod 65521).
pub(crate) fn adler32(bytes: &[u8]) -> u32 {
    const MOD_ADLER: u32 = 65521;
    let mut a: u32 = 1;
    let mut b: u32 = 0;
    for &byte in bytes {
        a = (a + byte as u32) % MOD_ADLER;
        b = (b + a) % MOD_ADLER;
    }
    (b << 16) | a
}

/// Wrap `data` in a valid zlib stream using uncompressed (stored) DEFLATE blocks.
/// Max stored block payload is 65535 bytes.
fn zlib_store(data: &[u8]) -> Vec<u8> {
    let block_count = if data.is_empty() {
        1
    } else {
        (data.len() + 65534) / 65535
    };
    let mut out = Vec::with_capacity(2 + block_count * 5 + data.len() + 4);

    // Zlib header: CMF=0x78 (deflate, 32K window), FLG=0x01 (check bits valid: 0x7801 % 31 == 0)
    out.push(0x78);
    out.push(0x01);

    if data.is_empty() {
        // Single empty final stored block.
        out.push(0x01); // BFINAL=1, BTYPE=00 (stored)
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0xFFFFu16.to_le_bytes());
    } else {
        let mut offset = 0usize;
        while offset < data.len() {
            let remaining = data.len() - offset;
            let chunk_len = remaining.min(65535);
            let is_final = offset + chunk_len == data.len();

            out.push(if is_final { 0x01 } else { 0x00 }); // BFINAL | BTYPE=00
            let len16 = chunk_len as u16;
            let nlen16 = !len16;
            out.extend_from_slice(&len16.to_le_bytes());
            out.extend_from_slice(&nlen16.to_le_bytes());
            out.extend_from_slice(&data[offset..offset + chunk_len]);
            offset += chunk_len;
        }
    }

    let checksum = adler32(data);
    out.extend_from_slice(&checksum.to_be_bytes());
    out
}
