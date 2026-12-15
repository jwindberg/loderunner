//! Classic Macintosh 512x342 1-bit framebuffer, sprite blitters, font, and palette modes.
//!
//! Classic Mac 1-bit convention: bit `1` = ink, bit `0` = paper.

use crate::assets::{Assets, MacSprite, SPRITE_H, SPRITE_W, TITLE_H, TITLE_PICT_RAW, TITLE_W};

pub const SCREEN_W: usize = 512;
pub const SCREEN_H: usize = 342;
pub const ROW_BYTES: usize = SCREEN_W / 8; // 64 bytes
pub const FB_BYTES: usize = ROW_BYTES * SCREEN_H; // 21,888 bytes

pub const PLAY_X: i32 = 4; // 4 + 28*18 = 508 (4px left/right border)
pub const PLAY_Y: i32 = 22; // 22 + 16*17 = 294
pub const PLAY_W: i32 = 28 * SPRITE_W as i32; // 504
pub const PLAY_H: i32 = 16 * SPRITE_H as i32; // 272

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Palette {
    /// Authentic 1984 Mac Plus (warm off-white paper, crisp black ink)
    ClassicMac,
    /// Authentic 1983 Apple II multi-color (black bg, cyan-blue bricks, white ladders/runner, orange guards/gold/dig/digits)
    AppleIIColor,
    /// Inverted dark mode (black background, crisp white sprites)
    DarkMode,
    /// Retro green phosphor CRT
    GreenPhosphor,
    /// Retro amber phosphor CRT
    AmberPhosphor,
}

impl Palette {
    pub fn next(self) -> Self {
        match self {
            Palette::ClassicMac => Palette::AppleIIColor,
            Palette::AppleIIColor => Palette::DarkMode,
            Palette::DarkMode => Palette::GreenPhosphor,
            Palette::GreenPhosphor => Palette::AmberPhosphor,
            Palette::AmberPhosphor => Palette::ClassicMac,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Palette::ClassicMac => "Classic Mac",
            Palette::AppleIIColor => "Apple II Color",
            Palette::DarkMode => "Dark Inverted",
            Palette::GreenPhosphor => "Green CRT",
            Palette::AmberPhosphor => "Amber CRT",
        }
    }

    /// Returns `(paper_xrgb, ink_xrgb)`.
    pub fn colors(self) -> (u32, u32) {
        match self {
            Palette::ClassicMac => (0x00F4F4EE, 0x00141418),
            Palette::AppleIIColor => (0x00000000, 0x00F2F4F8),
            Palette::DarkMode => (0x00101218, 0x00F0F4F8),
            Palette::GreenPhosphor => (0x0008160C, 0x0048F078),
            Palette::AmberPhosphor => (0x00160E04, 0x00FFB838),
        }
    }
}

pub const ACCENT_NONE: u8 = 0;
pub const ACCENT_LASER_ORANGE: u8 = 1;
pub const ACCENT_LASER_AQUA: u8 = 2;
pub const ACCENT_BLUE: u8 = 3;      // Apple II cyan-blue (bricks, stone, divider, SCORE/MEN/LEVEL labels)
pub const ACCENT_WHITE: u8 = 4;     // Apple II crisp white (ladders, ropes, runner, text)
pub const ACCENT_ORANGE: u8 = 5;    // Apple II vibrant orange (guards, score digits, dig sparks, trap)
pub const ACCENT_GOLD: u8 = 6;      // Apple II gold chest (orange with white highlight bands)
pub const ACCENT_STONE: u8 = 7;     // Apple II solid stone (deep bright cyan-blue)

pub struct Framebuffer {
    pub fb: Vec<u8>,
    /// Per-pixel semantic color tag used by `Palette::AppleIIColor`.
    pub accent: Vec<u8>,
}

impl Framebuffer {
    pub fn new() -> Self {
        Self {
            fb: vec![0u8; FB_BYTES],
            accent: vec![ACCENT_NONE; SCREEN_W * SCREEN_H],
        }
    }

    pub fn clear(&mut self, ink: bool) {
        self.fb.fill(if ink { 0xFF } else { 0x00 });
        self.accent.fill(ACCENT_NONE);
    }

    #[inline]
    pub fn set_accent(&mut self, x: i32, y: i32, tag: u8) {
        if x < 0 || y < 0 || x >= SCREEN_W as i32 || y >= SCREEN_H as i32 {
            return;
        }
        self.accent[(y as usize) * SCREEN_W + (x as usize)] = tag;
    }

    #[inline]
    pub fn set_pixel(&mut self, x: i32, y: i32, ink: bool) {
        if x < 0 || y < 0 || x >= SCREEN_W as i32 || y >= SCREEN_H as i32 {
            return;
        }
        let idx = (y as usize) * ROW_BYTES + ((x as usize) >> 3);
        let bit = 0x80u8 >> (x & 7);
        if ink {
            self.fb[idx] |= bit;
        } else {
            self.fb[idx] &= !bit;
        }
    }

    #[allow(dead_code)]
    #[inline]
    pub fn get_pixel(&self, x: i32, y: i32) -> bool {
        if x < 0 || y < 0 || x >= SCREEN_W as i32 || y >= SCREEN_H as i32 {
            return false;
        }
        let idx = (y as usize) * ROW_BYTES + ((x as usize) >> 3);
        (self.fb[idx] & (0x80u8 >> (x & 7))) != 0
    }

    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, ink: bool) {
        self.fill_rect_tagged(x, y, w, h, ink, ACCENT_NONE);
    }

    pub fn fill_rect_tagged(&mut self, x: i32, y: i32, w: i32, h: i32, ink: bool, tag: u8) {
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + w).min(SCREEN_W as i32);
        let y1 = (y + h).min(SCREEN_H as i32);
        for py in y0..y1 {
            for px in x0..x1 {
                self.set_pixel(px, py, ink);
                self.set_accent(px, py, if ink { tag } else { ACCENT_NONE });
            }
        }
    }

    pub fn stroke_rect(&mut self, x: i32, y: i32, w: i32, h: i32, ink: bool) {
        if w <= 0 || h <= 0 {
            return;
        }
        self.fill_rect(x, y, w, 1, ink);
        self.fill_rect(x, y + h - 1, w, 1, ink);
        self.fill_rect(x, y, 1, h, ink);
        self.fill_rect(x + w - 1, y, 1, h, ink);
    }

    /// Blit an 18x17 Mac sprite using copy (replace) mode with a semantic color tag.
    pub fn blit_sprite_copy_tagged(&mut self, spr: &MacSprite, x: i32, y: i32, tag: u8) {
        for sy in 0..SPRITE_H {
            let py = y + sy as i32;
            if py < 0 || py >= SCREEN_H as i32 {
                continue;
            }
            for sx in 0..SPRITE_W {
                let px = x + sx as i32;
                if px < 0 || px >= SCREEN_W as i32 {
                    continue;
                }
                let on = spr.pixel(sx, sy);
                self.set_pixel(px, py, on);
                let px_tag = if !on {
                    ACCENT_NONE
                } else if tag == ACCENT_GOLD {
                    // Classic Apple II gold chest: crisp white top/bottom rim & orange body
                    if sy <= 8 || sy >= 15 {
                        ACCENT_WHITE
                    } else {
                        ACCENT_ORANGE
                    }
                } else {
                    tag
                };
                self.set_accent(px, py, px_tag);
            }
        }
    }

    /// Blit a digging laser/spark sprite with vibrant Apple II orange sparks for `Palette::AppleIIColor`.
    pub fn blit_laser_sprite(&mut self, spr: &MacSprite, x: i32, y: i32, phase: usize) {
        for sy in 0..SPRITE_H {
            let py = y + sy as i32;
            if py < 0 || py >= SCREEN_H as i32 {
                continue;
            }
            for sx in 0..SPRITE_W {
                if !spr.pixel(sx, sy) {
                    continue;
                }
                let px = x + sx as i32;
                if px < 0 || px >= SCREEN_W as i32 {
                    continue;
                }
                self.set_pixel(px, py, true);
                let tag = if (sx + sy + phase) % 2 == 0 {
                    ACCENT_LASER_ORANGE
                } else {
                    ACCENT_LASER_AQUA
                };
                self.set_accent(px, py, tag);
            }
        }
    }

    /// Draw a digging laser beam segment between two playfield points (vibrant orange in `AppleIIColor`).
    pub fn draw_laser_beam(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, phase: usize) {
        let steps = (x1 - x0).abs().max((y1 - y0).abs()).max(1);
        for i in 0..=steps {
            let px = x0 + (x1 - x0) * i / steps;
            let py = y0 + (y1 - y0) * i / steps;
            let tag = if ((i as usize + phase) / 2) % 2 == 0 {
                ACCENT_LASER_ORANGE
            } else {
                ACCENT_LASER_AQUA
            };
            self.set_accent(px, py, tag);
            self.set_accent(
                px,
                py + 1,
                if tag == ACCENT_LASER_ORANGE {
                    ACCENT_LASER_AQUA
                } else {
                    ACCENT_LASER_ORANGE
                },
            );
        }
    }

    /// Blit an 18x17 Mac sprite using OR mode with a semantic color tag.
    pub fn blit_sprite_or_tagged(&mut self, spr: &MacSprite, x: i32, y: i32, tag: u8) {
        for sy in 0..SPRITE_H {
            let py = y + sy as i32;
            if py < 0 || py >= SCREEN_H as i32 {
                continue;
            }
            for sx in 0..SPRITE_W {
                if !spr.pixel(sx, sy) {
                    continue;
                }
                let px = x + sx as i32;
                if px < 0 || px >= SCREEN_W as i32 {
                    continue;
                }
                self.set_pixel(px, py, true);
                if tag == ACCENT_GOLD {
                    self.set_accent(px, py, if sy <= 8 || sy >= 15 { ACCENT_WHITE } else { ACCENT_ORANGE });
                } else if tag != ACCENT_NONE {
                    self.set_accent(px, py, tag);
                }
            }
        }
    }

    /// Blit an 18x17 Mac sprite with a 1px halo punch-out so characters stand out sharply
    /// over ladders, ropes, and bricks.
    pub fn blit_sprite_halo_tagged(&mut self, spr: &MacSprite, x: i32, y: i32, tag: u8) {
        // First punch 1-pixel paper outline around ink pixels (clipped to playfield)
        for sy in 0..SPRITE_H {
            let py = y + sy as i32;
            for sx in 0..SPRITE_W {
                if !spr.pixel(sx, sy) {
                    continue;
                }
                let px = x + sx as i32;
                for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                    let nx = px + dx;
                    let ny = py + dy;
                    if nx >= PLAY_X && nx < PLAY_X + PLAY_W && ny >= PLAY_Y && ny < PLAY_Y + PLAY_H {
                        self.set_pixel(nx, ny, false);
                        self.set_accent(nx, ny, ACCENT_NONE);
                    }
                }
            }
        }
        // Then draw ink pixels
        for sy in 0..SPRITE_H {
            let py = y + sy as i32;
            if py < PLAY_Y || py >= PLAY_Y + PLAY_H {
                continue;
            }
            for sx in 0..SPRITE_W {
                if !spr.pixel(sx, sy) {
                    continue;
                }
                let px = x + sx as i32;
                if px >= PLAY_X && px < PLAY_X + PLAY_W {
                    self.set_pixel(px, py, true);
                    // For Apple II guards (`ACCENT_ORANGE`), give the top head/visor a crisp white highlight like Apple II!
                    let px_tag = if tag == ACCENT_ORANGE && sy <= 3 {
                        ACCENT_WHITE
                    } else {
                        tag
                    };
                    self.set_accent(px, py, px_tag);
                }
            }
        }
    }

    /// Blit the 416x240 1984 Mac `PICT 256` title artwork at `(dst_x, dst_y)`.
    pub fn blit_title_pict(&mut self, dst_x: i32, dst_y: i32) {
        let row_bytes = TITLE_W / 8;
        for sy in 0..TITLE_H {
            let py = dst_y + sy as i32;
            if py < 0 || py >= SCREEN_H as i32 {
                continue;
            }
            for sx in 0..TITLE_W {
                let b = TITLE_PICT_RAW[sy * row_bytes + (sx >> 3)];
                let ink = ((b >> (7 - (sx & 7))) & 1) != 0;
                if ink {
                    self.set_pixel(dst_x + sx as i32, py, true);
                }
            }
        }
    }

    /// Draw a string using the authentic 18x17 Mac patterned status-bar sprites (`SCORE`, `MEN`, `LEVEL`, digits).
    /// In `AppleIIColor`, letters render in Apple II cyan-blue and digits render in Apple II orange!
    pub fn draw_mac_status_text(&mut self, assets: &Assets, text: &str, mut x: i32, y: i32) {
        for ch in text.chars() {
            if let Some(spr_id) = Assets::status_char_sprite(ch) {
                let tag = if ch.is_ascii_digit() {
                    ACCENT_ORANGE
                } else {
                    ACCENT_BLUE
                };
                self.blit_sprite_or_tagged(&assets.sprites[spr_id], x, y, tag);
            }
            x += SPRITE_W as i32;
        }
    }

    /// Apply classic Lode Runner iris wipe mask over the playfield.
    /// `radius_frac` in `0.0..=1.0`: `0.0` = completely closed (filled with ink), `1.0` = fully open.
    pub fn apply_iris_mask(&mut self, radius_frac: f32) {
        if radius_frac >= 0.999 {
            return;
        }
        let cx = PLAY_X as f32 + PLAY_W as f32 * 0.5;
        let cy = PLAY_Y as f32 + PLAY_H as f32 * 0.5;
        let rx = (PLAY_W as f32 * 0.52) * radius_frac.max(0.0);
        let ry = (PLAY_H as f32 * 0.52) * radius_frac.max(0.0);
        for py in PLAY_Y..(PLAY_Y + PLAY_H) {
            let dy = (py as f32 - cy) / ry.max(0.001);
            let dy2 = dy * dy;
            for px in PLAY_X..(PLAY_X + PLAY_W) {
                let dx = (px as f32 - cx) / rx.max(0.001);
                if dx * dx + dy2 > 1.0 {
                    // Classic stippled or solid curtain
                    self.set_pixel(px, py, true);
                }
            }
        }
    }

    /// Draw crisp 5x7 uppercase/ASCII bitmap text.
    pub fn draw_text(&mut self, text: &str, mut x: i32, y: i32, ink: bool) {
        for ch in text.chars() {
            let glyph = glyph_5x7(ch);
            for (row, &bits) in glyph.iter().enumerate() {
                for col in 0..5 {
                    if (bits >> (4 - col)) & 1 != 0 {
                        self.set_pixel(x + col, y + row as i32, ink);
                    }
                }
            }
            x += 6;
        }
    }

    pub fn draw_text_centered(&mut self, text: &str, y: i32, ink: bool) {
        let w = (text.chars().count() as i32) * 6 - 1;
        let x = (SCREEN_W as i32 - w) / 2;
        self.draw_text(text, x, y, ink);
    }

    /// Map physical window pixel coordinates `(wx, wy)` back to 512x342 framebuffer coordinates.
    pub fn window_to_fb_coords(wx: f64, wy: f64, win_w: usize, win_h: usize) -> Option<(i32, i32)> {
        if win_w == 0 || win_h == 0 {
            return None;
        }
        let scale_x = win_w / SCREEN_W;
        let scale_y = win_h / SCREEN_H;
        let int_scale = scale_x.min(scale_y);

        if int_scale >= 1 {
            let out_w = SCREEN_W * int_scale;
            let out_h = SCREEN_H * int_scale;
            let ox = (win_w - out_w) / 2;
            let oy = (win_h - out_h) / 2;
            let fx = (wx as i32 - ox as i32).div_euclid(int_scale as i32);
            let fy = (wy as i32 - oy as i32).div_euclid(int_scale as i32);
            if (0..SCREEN_W as i32).contains(&fx) && (0..SCREEN_H as i32).contains(&fy) {
                Some((fx, fy))
            } else {
                None
            }
        } else {
            let scale = (win_w as f64 / SCREEN_W as f64).min(win_h as f64 / SCREEN_H as f64);
            let out_w = (SCREEN_W as f64 * scale).max(1.0).min(win_w as f64);
            let out_h = (SCREEN_H as f64 * scale).max(1.0).min(win_h as f64);
            let ox = (win_w as f64 - out_w) * 0.5;
            let oy = (win_h as f64 - out_h) * 0.5;
            if wx < ox || wy < oy || wx >= ox + out_w || wy >= oy + out_h {
                return None;
            }
            let fx = (((wx - ox) / out_w) * SCREEN_W as f64) as i32;
            let fy = (((wy - oy) / out_h) * SCREEN_H as f64) as i32;
            Some((
                fx.clamp(0, SCREEN_W as i32 - 1),
                fy.clamp(0, SCREEN_H as i32 - 1),
            ))
        }
    }

    /// Present the 512x342 1-bit framebuffer scaled (aspect-preserving, centered) into a softbuffer XRGB surface.
    pub fn present_to_xrgb(&self, dst: &mut [u32], dst_w: usize, dst_h: usize, palette: Palette) {
        let (paper, ink) = palette.colors();
        let border = if palette == Palette::ClassicMac {
            0x00242428
        } else {
            paper
        };
        dst.fill(border);

        if dst_w == 0 || dst_h == 0 {
            return;
        }

        const A2_BLUE: u32 = 0x001FB8FF;
        const A2_STONE: u32 = 0x00169AE8;
        const A2_ORANGE: u32 = 0x00FF6A14;
        const A2_WHITE: u32 = 0x00F6F8FC;

        let pixel_color = |sx: usize, sy: usize| -> u32 {
            if palette == Palette::AppleIIColor {
                match self.accent[sy * SCREEN_W + sx] {
                    ACCENT_BLUE => return A2_BLUE,
                    ACCENT_STONE => return A2_STONE,
                    ACCENT_WHITE => return A2_WHITE,
                    ACCENT_ORANGE | ACCENT_LASER_ORANGE => return A2_ORANGE,
                    ACCENT_LASER_AQUA => return 0x00FFB040, // warm bright orange-gold sparkle
                    _ => {}
                }
            }
            if (self.fb[sy * ROW_BYTES + (sx >> 3)] & (0x80 >> (sx & 7))) != 0 {
                ink
            } else {
                paper
            }
        };

        // Prefer crisp integer scale when window is at least 1x, otherwise aspect-fit
        let scale_x = dst_w / SCREEN_W;
        let scale_y = dst_h / SCREEN_H;
        let int_scale = scale_x.min(scale_y);

        if int_scale >= 1 {
            let out_w = SCREEN_W * int_scale;
            let out_h = SCREEN_H * int_scale;
            let ox = (dst_w - out_w) / 2;
            let oy = (dst_h - out_h) / 2;

            for sy in 0..SCREEN_H {
                for sx in 0..SCREEN_W {
                    let color = pixel_color(sx, sy);
                    let base_y = oy + sy * int_scale;
                    let base_x = ox + sx * int_scale;
                    for dy in 0..int_scale {
                        let line = (base_y + dy) * dst_w + base_x;
                        for dx in 0..int_scale {
                            dst[line + dx] = color;
                        }
                    }
                }
            }
        } else {
            // Nearest-neighbor aspect-preserving downscale
            let scale = (dst_w as f32 / SCREEN_W as f32).min(dst_h as f32 / SCREEN_H as f32);
            let out_w = ((SCREEN_W as f32 * scale) as usize).max(1).min(dst_w);
            let out_h = ((SCREEN_H as f32 * scale) as usize).max(1).min(dst_h);
            let ox = (dst_w - out_w) / 2;
            let oy = (dst_h - out_h) / 2;
            for dy in 0..out_h {
                let sy = (dy * SCREEN_H) / out_h;
                for dx in 0..out_w {
                    let sx = (dx * SCREEN_W) / out_w;
                    dst[(oy + dy) * dst_w + (ox + dx)] = pixel_color(sx, sy);
                }
            }
        }
    }
}

fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
        '3' => [0x1E, 0x01, 0x01, 0x0E, 0x01, 0x01, 0x1E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        ':' => [0x00, 0x04, 0x04, 0x00, 0x04, 0x04, 0x00],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C],
        ',' => [0x00, 0x00, 0x00, 0x00, 0x04, 0x04, 0x08],
        '!' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x04],
        '?' => [0x0E, 0x11, 0x01, 0x06, 0x04, 0x00, 0x04],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        '+' => [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00],
        '/' => [0x01, 0x01, 0x02, 0x04, 0x08, 0x10, 0x10],
        '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        '[' => [0x0E, 0x08, 0x08, 0x08, 0x08, 0x08, 0x0E],
        ']' => [0x0E, 0x02, 0x02, 0x02, 0x02, 0x02, 0x0E],
        '#' => [0x0A, 0x0A, 0x1F, 0x0A, 0x1F, 0x0A, 0x0A],
        '>' => [0x10, 0x08, 0x04, 0x02, 0x04, 0x08, 0x10],
        '<' => [0x02, 0x04, 0x08, 0x10, 0x08, 0x04, 0x02],
        '_' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1F],
        '\'' => [0x04, 0x04, 0x08, 0x00, 0x00, 0x00, 0x00],
        _ => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
    }
}
