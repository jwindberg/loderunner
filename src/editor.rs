//! Built-in Classic Macintosh Lode Runner Level Editor.
//!
//! Supports both mouse painting/palette clicking and keyboard editing, uses the
//! authentic 1984 Mac editor sprites (`SPR_TRAP_EDITOR` "TRAP" brick and
//! `SPR_ESCAPE_EDITOR` hidden ladder), includes undo history, saves custom
//! levels in the exact 224-byte 1983/1984 binary format, and supports instant
//! in-place playtesting.

use crate::assets::{
    Assets, LEVEL_COLS, LEVEL_COUNT, LEVEL_ROWS, SPRITE_H, SPRITE_W, SPR_BAR, SPR_BRICK,
    SPR_EMPTY, SPR_ESCAPE_EDITOR, SPR_GOLD, SPR_GUARD_RUN_L, SPR_LADDER, SPR_PLAYER_RUN_R,
    SPR_SOLID, SPR_TRAP_EDITOR,
};
use crate::game::{
    MAX_ESCAPE_LADDERS, MAX_GUARDS, TILE_BRICK, TILE_EMPTY, TILE_ESCAPE, TILE_GOLD, TILE_GUARD,
    TILE_LADDER, TILE_PLAYER, TILE_ROPE, TILE_STONE, TILE_TRAP,
};
use crate::input::InputState;
use crate::video::{
    Framebuffer, ACCENT_BLUE, ACCENT_GOLD, ACCENT_NONE, ACCENT_ORANGE, ACCENT_STONE, ACCENT_WHITE,
    PLAY_H, PLAY_W, PLAY_X, PLAY_Y,
};

const MAX_UNDO: usize = 64;

/// Palette strip layout (10 clickable boxes at the bottom-left of the 512x342 screen).
const PAL_X0: i32 = 6;
const PAL_Y0: i32 = 301;
const PAL_CELL_W: i32 = 24;
const PAL_CELL_H: i32 = 34;

/// Clickable action buttons at bottom-right.
const BTN_Y: i32 = 324;
const BTN_H: i32 = 13;
const BTN_TEST: (i32, i32) = (260, 52); // x, w
const BTN_SAVE: (i32, i32) = (318, 52);
const BTN_CLEAR: (i32, i32) = (376, 56);
const BTN_ORIG: (i32, i32) = (438, 66);

pub enum EditorAction {
    None,
    Toast(String),
    TestPlay {
        level_idx: usize,
        grid: [[u8; LEVEL_COLS]; LEVEL_ROWS],
    },
    Exit,
}

pub struct LevelEditor {
    pub level_idx: usize, // 0..149
    pub grid: [[u8; LEVEL_COLS]; LEVEL_ROWS],
    pub selected_tile: u8, // 0..=9
    pub cursor_col: usize,
    pub cursor_row: usize,
    pub dirty: bool,
    pub has_saved_override: bool,
    pub blink: u32,
    undo_stack: Vec<[[u8; LEVEL_COLS]; LEVEL_ROWS]>,
    stroke_active: bool,
}

impl LevelEditor {
    pub fn open(level_idx: usize) -> Self {
        let idx = level_idx % LEVEL_COUNT;
        let has_saved_override = Assets::has_custom_level(idx);
        let grid = Assets::unpack_level(idx);
        Self {
            level_idx: idx,
            grid,
            selected_tile: TILE_BRICK,
            cursor_col: 14,
            cursor_row: 8,
            dirty: false,
            has_saved_override,
            blink: 0,
            undo_stack: Vec::new(),
            stroke_active: false,
        }
    }

    pub fn load_level(&mut self, level_idx: usize) {
        self.level_idx = level_idx % LEVEL_COUNT;
        self.has_saved_override = Assets::has_custom_level(self.level_idx);
        self.grid = Assets::unpack_level(self.level_idx);
        self.dirty = false;
        self.undo_stack.clear();
        self.stroke_active = false;
    }

    fn push_undo(&mut self) {
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.grid);
    }

    pub fn undo(&mut self) -> bool {
        if let Some(prev) = self.undo_stack.pop() {
            self.grid = prev;
            self.dirty = true;
            true
        } else {
            false
        }
    }

    /// Place a tile at `(row, col)` enforcing single-player uniqueness and classic caps.
    pub fn set_tile(&mut self, row: usize, col: usize, tile: u8) -> Option<&'static str> {
        if row >= LEVEL_ROWS || col >= LEVEL_COLS || tile > 9 {
            return None;
        }
        if self.grid[row][col] == tile {
            return None;
        }

        // Enforce single unique player spawn: move existing player cleanly
        if tile == TILE_PLAYER {
            for r in 0..LEVEL_ROWS {
                for c in 0..LEVEL_COLS {
                    if self.grid[r][c] == TILE_PLAYER {
                        self.grid[r][c] = TILE_EMPTY;
                    }
                }
            }
        } else if tile == TILE_GUARD {
            let cur_guards = self.count_tile(TILE_GUARD);
            if cur_guards >= MAX_GUARDS {
                return Some("MAX 5 GUARDS PER LEVEL");
            }
        } else if tile == TILE_ESCAPE {
            let cur_esc = self.count_tile(TILE_ESCAPE);
            if cur_esc >= MAX_ESCAPE_LADDERS {
                return Some("MAX 45 ESCAPE LADDERS");
            }
        }

        self.grid[row][col] = tile;
        self.dirty = true;
        None
    }

    pub fn count_tile(&self, tile: u8) -> usize {
        self.grid
            .iter()
            .flat_map(|r| r.iter())
            .filter(|&&t| t == tile)
            .count()
    }

    pub fn clear_canvas(&mut self) {
        self.push_undo();
        self.grid = [[TILE_EMPTY; LEVEL_COLS]; LEVEL_ROWS];
        self.dirty = true;
    }

    pub fn restore_original(&mut self) {
        self.push_undo();
        self.grid = Assets::unpack_original_level(self.level_idx);
        let _ = Assets::delete_custom_level(self.level_idx);
        self.has_saved_override = false;
        self.dirty = false;
    }

    pub fn save(&mut self) -> Result<(), String> {
        Assets::save_custom_level(self.level_idx, &self.grid)?;
        self.has_saved_override = true;
        self.dirty = false;
        Ok(())
    }

    pub fn step(&mut self, input: &InputState) -> EditorAction {
        self.blink = self.blink.wrapping_add(1);

        // Exit editor
        if input.escape_pressed {
            return EditorAction::Exit;
        }

        // Level switching
        if input.skip_level_pressed {
            let next = (self.level_idx + 1) % LEVEL_COUNT;
            self.load_level(next);
            return EditorAction::Toast(format!("EDITING LEVEL {:03}", self.level_idx + 1));
        }
        if input.prev_level_pressed {
            let prev = (self.level_idx + LEVEL_COUNT - 1) % LEVEL_COUNT;
            self.load_level(prev);
            return EditorAction::Toast(format!("EDITING LEVEL {:03}", self.level_idx + 1));
        }

        // Undo
        if input.undo_pressed {
            if self.undo() {
                return EditorAction::Toast("UNDO".to_string());
            } else {
                return EditorAction::Toast("NOTHING TO UNDO".to_string());
            }
        }

        // Digit keys 0..=9 select brush
        if let Some(d) = input.digit_pressed {
            if d <= 9 {
                self.selected_tile = d;
            }
        }

        // Keyboard actions
        if input.test_play_pressed {
            return self.request_test_play();
        }
        if input.save_pressed {
            return match self.save() {
                Ok(()) => EditorAction::Toast(format!("SAVED LEVEL {:03}", self.level_idx + 1)),
                Err(e) => EditorAction::Toast(format!("SAVE ERR: {}", e)),
            };
        }
        if input.clear_pressed {
            self.clear_canvas();
            return EditorAction::Toast("CLEARED CANVAS (U TO UNDO)".to_string());
        }
        if input.restore_orig_pressed {
            self.restore_original();
            return EditorAction::Toast(format!(
                "RESTORED ORIGINAL {:03}",
                self.level_idx + 1
            ));
        }

        // Keyboard cursor stepping (arrow keys)
        if input.step_left && self.cursor_col > 0 {
            self.cursor_col -= 1;
        }
        if input.step_right && self.cursor_col + 1 < LEVEL_COLS {
            self.cursor_col += 1;
        }
        if input.step_up && self.cursor_row > 0 {
            self.cursor_row -= 1;
        }
        if input.step_down && self.cursor_row + 1 < LEVEL_ROWS {
            self.cursor_row += 1;
        }

        // Keyboard place / erase
        if input.confirm_pressed {
            self.push_undo();
            if let Some(warn) = self.set_tile(self.cursor_row, self.cursor_col, self.selected_tile)
            {
                return EditorAction::Toast(warn.to_string());
            }
        }
        if input.backspace_pressed || input.delete_pressed {
            self.push_undo();
            self.set_tile(self.cursor_row, self.cursor_col, TILE_EMPTY);
        }

        // Mouse handling
        if let Some((mx, my)) = input.mouse_fb {
            // Check clicks on bottom palette or buttons first
            if input.mouse_left_pressed && my >= PLAY_Y + PLAY_H {
                if let Some(tile) = hit_palette(mx, my) {
                    self.selected_tile = tile;
                    return EditorAction::None;
                }
                if hit_rect(mx, my, BTN_TEST.0, BTN_Y, BTN_TEST.1, BTN_H) {
                    return self.request_test_play();
                }
                if hit_rect(mx, my, BTN_SAVE.0, BTN_Y, BTN_SAVE.1, BTN_H) {
                    return match self.save() {
                        Ok(()) => {
                            EditorAction::Toast(format!("SAVED LEVEL {:03}", self.level_idx + 1))
                        }
                        Err(e) => EditorAction::Toast(format!("SAVE ERR: {}", e)),
                    };
                }
                if hit_rect(mx, my, BTN_CLEAR.0, BTN_Y, BTN_CLEAR.1, BTN_H) {
                    self.clear_canvas();
                    return EditorAction::Toast("CLEARED CANVAS (U TO UNDO)".to_string());
                }
                if hit_rect(mx, my, BTN_ORIG.0, BTN_Y, BTN_ORIG.1, BTN_H) {
                    self.restore_original();
                    return EditorAction::Toast(format!(
                        "RESTORED ORIGINAL {:03}",
                        self.level_idx + 1
                    ));
                }
            }

            // Mouse inside playfield grid
            if mx >= PLAY_X && mx < PLAY_X + PLAY_W && my >= PLAY_Y && my < PLAY_Y + PLAY_H {
                let col = ((mx - PLAY_X) as usize / SPRITE_W).min(LEVEL_COLS - 1);
                let row = ((my - PLAY_Y) as usize / SPRITE_H).min(LEVEL_ROWS - 1);
                self.cursor_col = col;
                self.cursor_row = row;

                if input.mouse_left_held || input.mouse_left_pressed {
                    if !self.stroke_active {
                        self.push_undo();
                        self.stroke_active = true;
                    }
                    if let Some(warn) = self.set_tile(row, col, self.selected_tile) {
                        return EditorAction::Toast(warn.to_string());
                    }
                } else if input.mouse_right_held || input.mouse_right_pressed {
                    if !self.stroke_active {
                        self.push_undo();
                        self.stroke_active = true;
                    }
                    self.set_tile(row, col, TILE_EMPTY);
                } else {
                    self.stroke_active = false;
                }
            } else if !input.mouse_left_held && !input.mouse_right_held {
                self.stroke_active = false;
            }
        } else if !input.mouse_left_held && !input.mouse_right_held {
            self.stroke_active = false;
        }

        EditorAction::None
    }

    fn request_test_play(&self) -> EditorAction {
        if self.count_tile(TILE_PLAYER) == 0 {
            return EditorAction::Toast("PLACE A RUNNER (KEY 9) TO TEST!".to_string());
        }
        EditorAction::TestPlay {
            level_idx: self.level_idx,
            grid: self.grid,
        }
    }

    pub fn render(&self, fb: &mut Framebuffer, assets: &Assets) {
        // 1. Playfield background + subtle grid corner dots on empty tiles
        fb.fill_rect(PLAY_X, PLAY_Y, PLAY_W, PLAY_H, false);
        for r in 0..LEVEL_ROWS {
            for c in 0..LEVEL_COLS {
                let x = PLAY_X + (c * SPRITE_W) as i32;
                let y = PLAY_Y + (r * SPRITE_H) as i32;
                let tile = self.grid[r][c];
                let spr_id = editor_tile_sprite(tile);
                if spr_id != SPR_EMPTY {
                    fb.blit_sprite_copy_tagged(&assets.sprites[spr_id], x, y, editor_tile_tag(tile));
                } else {
                    // Faint Classic Mac dot-grid guide
                    fb.set_pixel(x, y, true);
                }
            }
        }

        // 2. Cursor box on hovered / active tile
        let cx = PLAY_X + (self.cursor_col * SPRITE_W) as i32;
        let cy = PLAY_Y + (self.cursor_row * SPRITE_H) as i32;
        let blink_on = (self.blink / 8) % 2 == 0;
        if blink_on {
            fb.stroke_rect(cx, cy, SPRITE_W as i32, SPRITE_H as i32, true);
            fb.stroke_rect(cx + 1, cy + 1, SPRITE_W as i32 - 2, SPRITE_H as i32 - 2, false);
        } else {
            // Dashed corners
            for &(dx, dy) in &[
                (0, 0),
                (1, 0),
                (0, 1),
                (SPRITE_W as i32 - 1, 0),
                (SPRITE_W as i32 - 2, 0),
                (SPRITE_W as i32 - 1, 1),
                (0, SPRITE_H as i32 - 1),
                (1, SPRITE_H as i32 - 1),
                (0, SPRITE_H as i32 - 2),
                (SPRITE_W as i32 - 1, SPRITE_H as i32 - 1),
                (SPRITE_W as i32 - 2, SPRITE_H as i32 - 1),
                (SPRITE_W as i32 - 1, SPRITE_H as i32 - 2),
            ] {
                fb.set_pixel(cx + dx, cy + dy, true);
            }
        }

        // 3. Divider bar
        fb.fill_rect(0, PLAY_Y + PLAY_H + 1, 512, 3, true);
        fb.fill_rect(0, PLAY_Y + PLAY_H + 4, 512, 46, false);

        // 4. 10-tile Mac Sprite Palette (keys 0..=9)
        for tile in 0..=9u8 {
            let px = PAL_X0 + (tile as i32) * PAL_CELL_W;
            let py = PAL_Y0;
            let selected = tile == self.selected_tile;

            fb.fill_rect(px, py, PAL_CELL_W - 2, PAL_CELL_H, false);
            if selected {
                fb.stroke_rect(px - 1, py - 1, PAL_CELL_W, PAL_CELL_H + 2, true);
                fb.stroke_rect(px, py, PAL_CELL_W - 2, PAL_CELL_H, true);
            } else {
                fb.stroke_rect(px, py, PAL_CELL_W - 2, PAL_CELL_H, true);
            }

            let spr_id = editor_tile_sprite(tile);
            if spr_id != SPR_EMPTY {
                fb.blit_sprite_or_tagged(
                    &assets.sprites[spr_id],
                    px + 2,
                    py + 2,
                    editor_tile_tag(tile),
                );
            } else {
                // Draw subtle X for empty/eraser
                fb.draw_text("E", px + 8, py + 7, true);
            }

            // Key label strip at bottom of palette cell
            if selected {
                fb.fill_rect(px + 1, py + 21, PAL_CELL_W - 4, 12, true);
                fb.draw_text(&format!("{}", tile), px + 8, py + 24, false);
            } else {
                fb.fill_rect(px + 1, py + 21, PAL_CELL_W - 4, 1, true);
                fb.draw_text(&format!("{}", tile), px + 8, py + 24, true);
            }
        }

        // 5. Right-side inspector & clickable buttons
        let marker = if self.dirty {
            "*"
        } else if self.has_saved_override {
            "+"
        } else {
            ""
        };
        let header = format!(
            "LVL {:03}{}  {}:{}",
            self.level_idx + 1,
            marker,
            self.selected_tile,
            tile_name(self.selected_tile)
        );
        fb.draw_text(&header, 260, 301, true);

        let stats = format!(
            "P:{}  G:{}/5  GOLD:{}  ESC:{}",
            self.count_tile(TILE_PLAYER),
            self.count_tile(TILE_GUARD),
            self.count_tile(TILE_GOLD),
            self.count_tile(TILE_ESCAPE)
        );
        fb.draw_text(&stats, 260, 312, true);

        draw_button(fb, BTN_TEST.0, BTN_Y, BTN_TEST.1, BTN_H, "T:TEST");
        draw_button(fb, BTN_SAVE.0, BTN_Y, BTN_SAVE.1, BTN_H, "S:SAVE");
        draw_button(fb, BTN_CLEAR.0, BTN_Y, BTN_CLEAR.1, BTN_H, "X:CLR");
        draw_button(fb, BTN_ORIG.0, BTN_Y, BTN_ORIG.1, BTN_H, "O:ORIG");
    }
}

fn draw_button(fb: &mut Framebuffer, x: i32, y: i32, w: i32, h: i32, label: &str) {
    fb.fill_rect(x + 1, y + 1, w, h, true); // 1px Mac drop shadow
    fb.fill_rect(x, y, w, h, false);
    fb.stroke_rect(x, y, w, h, true);
    let tw = (label.len() as i32) * 6 - 1;
    let tx = x + (w - tw) / 2;
    fb.draw_text(label, tx, y + 3, true);
}

fn hit_rect(mx: i32, my: i32, x: i32, y: i32, w: i32, h: i32) -> bool {
    mx >= x && mx < x + w && my >= y && my < y + h
}

fn hit_palette(mx: i32, my: i32) -> Option<u8> {
    if my < PAL_Y0 || my >= PAL_Y0 + PAL_CELL_H {
        return None;
    }
    let rel_x = mx - PAL_X0;
    if rel_x < 0 {
        return None;
    }
    let idx = rel_x / PAL_CELL_W;
    if (0..=9).contains(&idx) {
        Some(idx as u8)
    } else {
        None
    }
}

pub fn editor_tile_tag(tile: u8) -> u8 {
    match tile {
        TILE_BRICK => ACCENT_BLUE,
        TILE_STONE => ACCENT_STONE,
        TILE_LADDER | TILE_ROPE | TILE_PLAYER => ACCENT_WHITE,
        TILE_TRAP => ACCENT_ORANGE,
        TILE_ESCAPE => ACCENT_BLUE,
        TILE_GOLD => ACCENT_GOLD,
        TILE_GUARD => ACCENT_ORANGE,
        _ => ACCENT_NONE,
    }
}

pub fn editor_tile_sprite(tile: u8) -> usize {
    match tile {
        TILE_EMPTY => SPR_EMPTY,
        TILE_BRICK => SPR_BRICK,
        TILE_STONE => SPR_SOLID,
        TILE_LADDER => SPR_LADDER,
        TILE_ROPE => SPR_BAR,
        TILE_TRAP => SPR_TRAP_EDITOR,
        TILE_ESCAPE => SPR_ESCAPE_EDITOR,
        TILE_GOLD => SPR_GOLD,
        TILE_GUARD => SPR_GUARD_RUN_L[0],
        TILE_PLAYER => SPR_PLAYER_RUN_R[0],
        _ => SPR_EMPTY,
    }
}

pub fn tile_name(tile: u8) -> &'static str {
    match tile {
        TILE_EMPTY => "ERASE",
        TILE_BRICK => "BRICK",
        TILE_STONE => "STONE",
        TILE_LADDER => "LADDER",
        TILE_ROPE => "ROPE",
        TILE_TRAP => "TRAP BRICK",
        TILE_ESCAPE => "ESC LADDER",
        TILE_GOLD => "GOLD",
        TILE_GUARD => "GUARD",
        TILE_PLAYER => "RUNNER",
        _ => "?",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_and_unpack_roundtrips_all_150_levels() {
        for i in 0..LEVEL_COUNT {
            let orig = Assets::unpack_original_level(i);
            let packed = Assets::pack_level_bytes(&orig);
            let unpacked = Assets::unpack_level_bytes(&packed);
            assert_eq!(orig, unpacked, "roundtrip failed on level {}", i + 1);
        }
    }

    #[test]
    fn editor_enforces_single_player_and_undo() {
        let mut ed = LevelEditor::open(0);
        ed.clear_canvas();
        assert_eq!(ed.count_tile(TILE_PLAYER), 0);

        ed.set_tile(5, 5, TILE_PLAYER);
        assert_eq!(ed.count_tile(TILE_PLAYER), 1);
        assert_eq!(ed.grid[5][5], TILE_PLAYER);

        // Placing another player moves the old one
        ed.push_undo();
        ed.set_tile(10, 12, TILE_PLAYER);
        assert_eq!(ed.count_tile(TILE_PLAYER), 1);
        assert_eq!(ed.grid[5][5], TILE_EMPTY);
        assert_eq!(ed.grid[10][12], TILE_PLAYER);

        // Undo restores previous position
        assert!(ed.undo());
        assert_eq!(ed.grid[5][5], TILE_PLAYER);
        assert_eq!(ed.grid[10][12], TILE_EMPTY);
    }

    #[test]
    fn editor_enforces_guard_cap() {
        let mut ed = LevelEditor::open(0);
        ed.clear_canvas();
        for c in 0..5 {
            assert!(ed.set_tile(4, c, TILE_GUARD).is_none());
        }
        assert!(ed.set_tile(4, 5, TILE_GUARD).is_some());
        assert_eq!(ed.count_tile(TILE_GUARD), 5);
    }
}
