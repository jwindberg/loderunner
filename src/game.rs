//! Faithful 1983 Apple II / 1984 Classic Mac Lode Runner simulation engine.
//!
//! Derived directly from `reference/lode_runner_reveng/main.nw` (Douglas E. Smith's
//! original 6502 rules) and rendered with the 1984 Classic Mac 18x17 sprites.

use crate::assets::{
    Assets, LEVEL_COLS, LEVEL_COUNT, LEVEL_ROWS, SPRITE_H, SPRITE_W, SPR_BRICK, SPR_DIG_BRICK,
    SPR_DIG_SPARK_L, SPR_DIG_SPARK_R, SPR_EMPTY, SPR_GOLD, SPR_GUARD_BAR_L, SPR_GUARD_BAR_R,
    SPR_GUARD_CLIMB, SPR_GUARD_FALL_L, SPR_GUARD_FALL_R, SPR_GUARD_REBORN, SPR_GUARD_RUN_L,
    SPR_GUARD_RUN_R, SPR_HOLE_REGEN_0, SPR_HOLE_REGEN_1, SPR_LADDER, SPR_PLAYER_BAR_L,
    SPR_PLAYER_BAR_R, SPR_PLAYER_CLIMB, SPR_PLAYER_DIG_L, SPR_PLAYER_DIG_R, SPR_PLAYER_FALL_L,
    SPR_PLAYER_FALL_R, SPR_PLAYER_RUN_L, SPR_PLAYER_RUN_R, SPR_SOLID,
};
use crate::audio::SoundEffect;
use crate::video::{
    Framebuffer, ACCENT_BLUE, ACCENT_GOLD, ACCENT_NONE, ACCENT_ORANGE, ACCENT_STONE, ACCENT_WHITE,
    PLAY_X, PLAY_Y,
};

pub const TILE_EMPTY: u8 = 0;
pub const TILE_BRICK: u8 = 1;
pub const TILE_STONE: u8 = 2;
pub const TILE_LADDER: u8 = 3;
pub const TILE_ROPE: u8 = 4;
pub const TILE_TRAP: u8 = 5;
pub const TILE_ESCAPE: u8 = 6;
pub const TILE_GOLD: u8 = 7;
pub const TILE_GUARD: u8 = 8;
pub const TILE_PLAYER: u8 = 9;

pub const MAX_GUARDS: usize = 5;
pub const MAX_ESCAPE_LADDERS: usize = 45;
pub const MAX_HOLES: usize = 30;
pub const HOLE_REFILL_TICKS: u16 = 180;
pub const GUARD_RESURRECT_TICKS: u8 = 20;

/// Sub-tile pixel offsets for `adj` in `0..=4` (center = 2) on 18x17 Mac tiles.
pub const X_SUB_PX: [i32; 5] = [-7, -4, 0, 4, 7];
pub const Y_SUB_PX: [i32; 5] = [-7, -3, 0, 3, 7];

/// Guard move-cadence patterns per 3 ticks (`GUARD_PATTERNS_LIST` in `main.nw` L8867).
const GUARD_PATTERNS_LIST: [[u8; 3]; 12] = [
    [0x00, 0x00, 0x00], // 0 guards
    [0x00, 0x01, 0x01], // 1
    [0x01, 0x01, 0x01], // 2
    [0x01, 0x03, 0x01], // 3
    [0x01, 0x03, 0x03], // 4
    [0x03, 0x03, 0x03], // 5
    [0x03, 0x03, 0x07], // 6 (loop 1+)
    [0x03, 0x07, 0x07], // 7 (loop 2+)
    [0x07, 0x07, 0x07], // 8 (loop 3+)
    [0x07, 0x07, 0x0F], // 9
    [0x07, 0x0F, 0x0F], // 10
    [0x0F, 0x0F, 0x0F], // 11
];

/// Trapped-in-hole timer start value by loop (`GUARD_GOLD_TIMER_START_VALUES`, L6384).
const GUARD_TRAPPED_TIMER_VALUES: [i8; 13] = [
    38, 38, 46, 68, 71, 73, 74, 75, 76, 77, 78, 79, 80,
];

/// Shaking `x_adj` values for trapped guard `gold_timer` in `7..=12` (`GUARD_X_ADJ_TABLE`, L6727).
const GUARD_SHAKE_X_ADJ: [i8; 6] = [2, 1, 2, 3, 2, 1];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DigState {
    pub dir: i8,       // -1 = left, +1 = right
    pub target_col: usize,
    pub target_row: usize,
    pub step: u8,      // 0..=12
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hole {
    pub row: usize,
    pub col: usize,
    pub timer: u16, // 0 = inactive, 1..=180 active
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EscapeLadder {
    pub row: usize,
    pub col: usize,
    pub revealed: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Player {
    pub col: usize,
    pub row: usize,
    pub x_adj: i8,        // 0..=4, center = 2
    pub y_adj: i8,        // 0..=4, center = 2
    pub facing_right: bool,
    pub anim_state: u8,   // 0..=17 matching Apple II SPRITE_ANIM_SEQS
    pub falling: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Guard {
    pub col: usize,
    pub row: usize,
    pub x_adj: i8,         // 0..=4, center = 2
    pub y_adj: i8,         // 0..=4, center = 2
    pub facing_right: bool,
    pub anim_state: u8,    // 0..=15 matching Apple II GUARD_ANIM_SPRITES
    /// Signed 8-bit state machine (`GUARD_GOLD_TIMER`):
    /// - `0`: normal, empty-handed
    /// - `< 0` (`-28..-1`): carrying gold (counts up toward 0 on tile crossings)
    /// - `> 0` (`1..=127`): trapped in dug hole (counts down; 12..=7 shake, 6..=0 climb-out & gravity immunity; 127 while resurrecting)
    pub gold_timer: i8,
    pub resurrect_timer: u8, // 0 = active, 1..=20 = resurrecting egg
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TickOutcome {
    Running,
    Died,
    LevelCleared,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct FrameInput {
    pub up: bool,
    pub down: bool,
    pub left: bool,
    pub right: bool,
    pub dig_left: bool,
    pub dig_right: bool,
}

pub struct GameEngine {
    pub board_active: [[u8; LEVEL_COLS]; LEVEL_ROWS],
    pub board_static: [[u8; LEVEL_COLS]; LEVEL_ROWS],

    pub player: Player,
    pub guards: Vec<Guard>,
    pub escape_ladders: Vec<EscapeLadder>,
    pub holes: [Hole; MAX_HOLES],
    pub dig: Option<DigState>,

    pub gold_count: u16,
    pub escape_ladders_all_shown: bool,
    pub escape_sound_played: bool,

    pub level_num: u16,            // 1-based display level
    pub disk_level_idx: usize,     // 0..149
    pub guard_pattern_offset: usize,
    pub guard_patterns: [u8; 3],
    pub guard_trapped_start: i8,
    pub guard_phase: usize,        // 0..3
    pub guard_next_idx: usize,     // round-robin 0..guards.len()
    pub resurrect_col: usize,      // 0..27 cycling every tick

    pub lives: u8,
    pub score: u32,
    pub alive: bool,
    pub high_score_eligible: bool,

    pub tick_count: u64,
    pub sound_events: Vec<SoundEffect>,
    pub stop_fall_sound: bool,
    didnt_pick_up_gold: bool,
}

impl GameEngine {
    pub fn new(start_level: u16) -> Self {
        let mut engine = Self {
            board_active: [[TILE_EMPTY; LEVEL_COLS]; LEVEL_ROWS],
            board_static: [[TILE_EMPTY; LEVEL_COLS]; LEVEL_ROWS],
            player: Player {
                col: 0,
                row: 0,
                x_adj: 2,
                y_adj: 2,
                facing_right: true,
                anim_state: 8,
                falling: false,
            },
            guards: Vec::new(),
            escape_ladders: Vec::new(),
            holes: [Hole {
                row: 0,
                col: 0,
                timer: 0,
            }; MAX_HOLES],
            dig: None,
            gold_count: 0,
            escape_ladders_all_shown: false,
            escape_sound_played: false,
            level_num: start_level.max(1),
            disk_level_idx: (start_level.saturating_sub(1) as usize) % LEVEL_COUNT,
            guard_pattern_offset: 0,
            guard_patterns: GUARD_PATTERNS_LIST[0],
            guard_trapped_start: GUARD_TRAPPED_TIMER_VALUES[0],
            guard_phase: 2, // first tick wraps (2+1)%3 = 0
            guard_next_idx: 0,
            resurrect_col: 0,
            lives: 5,
            score: 0,
            alive: true,
            high_score_eligible: start_level <= 1,
            tick_count: 0,
            sound_events: Vec::new(),
            stop_fall_sound: false,
            didnt_pick_up_gold: true,
        };
        engine.load_current_level();
        engine
    }

    pub fn load_current_level(&mut self) {
        let raw = Assets::unpack_level(self.disk_level_idx);
        self.load_grid(&raw);
    }

    /// Initialize runtime boards & entities from a 16x28 raw level grid using the exact
    /// backwards scan (`row = 15..0, col = 27..0`) from `DRAW_LEVEL_PAGE2`.
    pub fn load_grid(&mut self, raw: &[[u8; LEVEL_COLS]; LEVEL_ROWS]) {
        self.board_active = [[TILE_EMPTY; LEVEL_COLS]; LEVEL_ROWS];
        self.board_static = [[TILE_EMPTY; LEVEL_COLS]; LEVEL_ROWS];
        self.guards.clear();
        self.escape_ladders.clear();
        for h in &mut self.holes {
            h.timer = 0;
        }
        self.dig = None;
        self.gold_count = 0;
        self.escape_ladders_all_shown = false;
        self.escape_sound_played = false;
        self.alive = true;
        self.guard_phase = 2;
        self.guard_next_idx = 0;
        self.sound_events.clear();
        self.stop_fall_sound = false;

        let mut player_placed = false;

        for r in (0..LEVEL_ROWS).rev() {
            for c in (0..LEVEL_COLS).rev() {
                let t = if raw[r][c] >= 10 { TILE_EMPTY } else { raw[r][c] };
                match t {
                    TILE_ESCAPE => {
                        if self.escape_ladders.len() < MAX_ESCAPE_LADDERS {
                            self.escape_ladders.push(EscapeLadder {
                                row: r,
                                col: c,
                                revealed: false,
                            });
                        }
                        self.board_active[r][c] = TILE_EMPTY;
                        self.board_static[r][c] = TILE_EMPTY;
                    }
                    TILE_GOLD => {
                        self.gold_count += 1;
                        self.board_active[r][c] = TILE_GOLD;
                        self.board_static[r][c] = TILE_GOLD;
                    }
                    TILE_GUARD => {
                        if self.guards.len() < MAX_GUARDS {
                            self.guards.push(Guard {
                                col: c,
                                row: r,
                                x_adj: 2,
                                y_adj: 2,
                                facing_right: false,
                                anim_state: 0,
                                gold_timer: 0,
                                resurrect_timer: 0,
                            });
                            self.board_static[r][c] = TILE_EMPTY;
                            self.board_active[r][c] = TILE_GUARD;
                        } else {
                            self.board_static[r][c] = TILE_EMPTY;
                            self.board_active[r][c] = TILE_EMPTY;
                        }
                    }
                    TILE_PLAYER => {
                        if !player_placed {
                            player_placed = true;
                            self.player = Player {
                                col: c,
                                row: r,
                                x_adj: 2,
                                y_adj: 2,
                                facing_right: true,
                                anim_state: 8,
                                falling: false,
                            };
                            self.board_static[r][c] = TILE_EMPTY;
                            self.board_active[r][c] = TILE_PLAYER;
                        } else {
                            self.board_static[r][c] = TILE_EMPTY;
                            self.board_active[r][c] = TILE_EMPTY;
                        }
                    }
                    _ => {
                        self.board_active[r][c] = t;
                        self.board_static[r][c] = t;
                    }
                }
            }
        }

        let pat_idx = (self.guard_pattern_offset + self.guards.len()).min(GUARD_PATTERNS_LIST.len() - 1);
        self.guard_patterns = GUARD_PATTERNS_LIST[pat_idx];
        self.guard_trapped_start =
            GUARD_TRAPPED_TIMER_VALUES[self.guard_pattern_offset.min(GUARD_TRAPPED_TIMER_VALUES.len() - 1)];
    }

    pub fn advance_to_next_level(&mut self) {
        self.level_num = self.level_num.saturating_add(1);
        self.disk_level_idx += 1;
        if self.disk_level_idx >= LEVEL_COUNT {
            self.disk_level_idx = 0;
            self.guard_pattern_offset += 1;
        }
        self.lives = self.lives.saturating_add(1);
        self.load_current_level();
    }

    pub fn skip_level(&mut self, delta: i32) {
        self.high_score_eligible = false;
        let cur = self.disk_level_idx as i32;
        let next = (cur + delta).rem_euclid(LEVEL_COUNT as i32) as usize;
        self.disk_level_idx = next;
        self.level_num = (next + 1) as u16;
        self.load_current_level();
    }

    pub fn add_score(&mut self, pts: u32) {
        self.score = (self.score + pts).min(99_999_999);
    }

    #[inline]
    fn restore_cell(&mut self, r: usize, c: usize) {
        let bg = self.board_static[r][c];
        self.board_active[r][c] = if bg == TILE_BRICK { TILE_EMPTY } else { bg };
    }

    /// Execute one canonical Lode Runner game tick (exact order from `.game_loop` L8934–8966).
    pub fn tick(&mut self, input: FrameInput, assets: &Assets) -> TickOutcome {
        self.tick_count += 1;
        self.sound_events.clear();
        self.stop_fall_sound = false;

        // 1. Move player
        self.move_player(input, assets);
        if !self.alive {
            return TickOutcome::Died;
        }

        // 2. Enable escape ladders if all gold collected
        if self.gold_count == 0 && !self.escape_ladders_all_shown {
            self.enable_escape_ladders();
        }

        // 3. Check level exit condition (top row, y_adj == 2, all gold collected)
        if self.player.row == 0 && self.player.y_adj == 2 && self.gold_count == 0 {
            return TickOutcome::LevelCleared;
        }

        // 4. Handle timers (guard resurrections, resurrect_col++, brick fill timers)
        self.handle_timers();
        if !self.alive {
            return TickOutcome::Died;
        }

        // 5. Move guards
        self.move_guards();
        if !self.alive {
            return TickOutcome::Died;
        }

        TickOutcome::Running
    }

    // -------------------------------------------------------------------------
    // Player Movement, Falling, Gold Pickup, Digging
    // -------------------------------------------------------------------------

    fn move_player(&mut self, input: FrameInput, assets: &Assets) {
        self.didnt_pick_up_gold = true;

        // Locked in multi-tick dig sequence?
        if self.dig.is_some() {
            self.continue_dig(assets);
            return;
        }

        // Check falling condition (`MOVE_PLAYER` L6115–6202)
        let should_fall = self.check_player_should_fall();
        if should_fall {
            if !self.player.falling {
                self.player.falling = true;
                self.sound_events.push(SoundEffect::Fall);
            }
            self.player_fall_step(assets);
            return;
        } else if self.player.falling {
            self.player.falling = false;
            self.stop_fall_sound = true;
        }

        // Dual-axis command priority (L6215–6255):
        // Up -> Down -> DigLeft -> DigRight -> Left -> Right
        let mut acted = false;
        if input.up && !input.down {
            acted = self.try_player_up(assets);
        } else if input.down && !input.up {
            acted = self.try_player_down(assets);
        }

        if !acted {
            if input.dig_left && !input.dig_right {
                acted = self.try_start_dig(-1, assets);
            } else if input.dig_right && !input.dig_left {
                acted = self.try_start_dig(1, assets);
            }
        }

        if !acted {
            if input.left && !input.right {
                self.try_player_left(assets);
            } else if input.right && !input.left {
                self.try_player_right(assets);
            }
        }
    }

    fn check_player_should_fall(&self) -> bool {
        let r = self.player.row;
        let c = self.player.col;
        let bg = self.board_static[r][c];
        if bg == TILE_LADDER {
            return false;
        }
        if bg == TILE_ROPE && self.player.y_adj == 2 {
            return false;
        }
        if self.player.y_adj < 2 {
            return true;
        }
        if r >= LEVEL_ROWS - 1 {
            return false;
        }
        let fg_below = self.board_active[r + 1][c];
        if fg_below == TILE_EMPTY {
            return true;
        }
        if fg_below == TILE_GUARD {
            return false; // standing/walking on guard's head!
        }
        let bg_below = self.board_static[r + 1][c];
        !matches!(bg_below, TILE_BRICK | TILE_STONE | TILE_LADDER)
    }

    fn player_fall_step(&mut self, assets: &Assets) {
        self.nudge_player_x();
        self.player.anim_state = if self.player.facing_right { 15 } else { 7 };
        self.player.y_adj += 1;
        if self.player.y_adj >= 5 {
            let old_r = self.player.row;
            let c = self.player.col;
            self.restore_cell(old_r, c);
            self.player.row += 1;
            self.player.y_adj = 0;
            self.board_active[self.player.row][c] = TILE_PLAYER;
        } else {
            self.check_player_gold_pickup();
        }
        self.check_player_guard_overlap(assets);
    }

    fn nudge_player_x(&mut self) {
        if self.player.x_adj < 2 {
            self.player.x_adj += 1;
            self.check_player_gold_pickup();
        } else if self.player.x_adj > 2 {
            self.player.x_adj -= 1;
            self.check_player_gold_pickup();
        }
    }

    fn nudge_player_y(&mut self) {
        if self.player.y_adj < 2 {
            self.player.y_adj += 1;
            self.check_player_gold_pickup();
        } else if self.player.y_adj > 2 {
            self.player.y_adj -= 1;
            self.check_player_gold_pickup();
        }
    }

    fn check_player_gold_pickup(&mut self) {
        if self.player.x_adj == 2 && self.player.y_adj == 2 {
            let r = self.player.row;
            let c = self.player.col;
            if self.board_static[r][c] == TILE_GOLD {
                self.board_static[r][c] = TILE_EMPTY;
                self.gold_count = self.gold_count.saturating_sub(1);
                self.didnt_pick_up_gold = false;
                self.add_score(250);
                self.sound_events.push(SoundEffect::Gold);
            }
        }
    }

    fn try_player_up(&mut self, assets: &Assets) -> bool {
        let r = self.player.row;
        let c = self.player.col;
        let bg = self.board_static[r][c];
        if bg == TILE_LADDER {
            if self.player.y_adj < 3 {
                if r == 0 {
                    return false;
                }
                let above = self.board_active[r - 1][c];
                if matches!(above, TILE_BRICK | TILE_STONE | TILE_TRAP) {
                    return false;
                }
            }
        } else {
            // Only allowed when finishing stepping off the top of a ladder
            if !(self.player.y_adj >= 3 && r + 1 < LEVEL_ROWS && self.board_static[r + 1][c] == TILE_LADDER)
            {
                return false;
            }
        }

        self.nudge_player_x();
        self.player.y_adj -= 1;
        if self.player.y_adj < 0 {
            self.restore_cell(r, c);
            self.player.row -= 1;
            self.player.y_adj = 4;
            self.board_active[self.player.row][c] = TILE_PLAYER;
        } else {
            self.check_player_gold_pickup();
        }
        self.player.anim_state = inc_anim(self.player.anim_state, 16, 17);
        self.check_player_guard_overlap(assets);
        true
    }

    fn try_player_down(&mut self, assets: &Assets) -> bool {
        let r = self.player.row;
        let c = self.player.col;
        if self.player.y_adj >= 2 {
            if r >= LEVEL_ROWS - 1 {
                return false;
            }
            let below = self.board_active[r + 1][c];
            if matches!(below, TILE_BRICK | TILE_STONE) {
                return false;
            }
        }

        self.nudge_player_x();
        self.player.y_adj += 1;
        if self.player.y_adj >= 5 {
            self.restore_cell(r, c);
            self.player.row += 1;
            self.player.y_adj = 0;
            self.board_active[self.player.row][c] = TILE_PLAYER;
        } else {
            self.check_player_gold_pickup();
        }
        self.player.anim_state = inc_anim(self.player.anim_state, 16, 17);
        self.check_player_guard_overlap(assets);
        true
    }

    fn try_player_left(&mut self, assets: &Assets) -> bool {
        let r = self.player.row;
        let c = self.player.col;
        if self.player.x_adj < 3 {
            if c == 0 {
                return false;
            }
            let left_tile = self.board_active[r][c - 1];
            if matches!(left_tile, TILE_BRICK | TILE_STONE | TILE_TRAP) {
                return false;
            }
        }
        self.player.facing_right = false;
        self.nudge_player_y();
        self.player.x_adj -= 1;
        if self.player.x_adj < 0 {
            self.restore_cell(r, c);
            self.player.col -= 1;
            self.player.x_adj = 4;
            self.board_active[r][self.player.col] = TILE_PLAYER;
        } else {
            self.check_player_gold_pickup();
        }
        if self.board_static[r][self.player.col] == TILE_ROPE {
            self.player.anim_state = inc_anim(self.player.anim_state, 3, 5);
        } else {
            self.player.anim_state = inc_anim(self.player.anim_state, 0, 2);
        }
        self.check_player_guard_overlap(assets);
        true
    }

    fn try_player_right(&mut self, assets: &Assets) -> bool {
        let r = self.player.row;
        let c = self.player.col;
        if self.player.x_adj >= 2 {
            if c >= LEVEL_COLS - 1 {
                return false;
            }
            let right_tile = self.board_active[r][c + 1];
            if matches!(right_tile, TILE_BRICK | TILE_STONE | TILE_TRAP) {
                return false;
            }
        }
        self.player.facing_right = true;
        self.nudge_player_y();
        self.player.x_adj += 1;
        if self.player.x_adj >= 5 {
            self.restore_cell(r, c);
            self.player.col += 1;
            self.player.x_adj = 0;
            self.board_active[r][self.player.col] = TILE_PLAYER;
        } else {
            self.check_player_gold_pickup();
        }
        if self.board_static[r][self.player.col] == TILE_ROPE {
            self.player.anim_state = inc_anim(self.player.anim_state, 11, 13);
        } else {
            self.player.anim_state = inc_anim(self.player.anim_state, 8, 10);
        }
        self.check_player_guard_overlap(assets);
        true
    }

    fn try_start_dig(&mut self, dir: i8, assets: &Assets) -> bool {
        let r = self.player.row;
        let c = self.player.col;
        if r >= LEVEL_ROWS - 1 {
            return false;
        }
        let target_col = if dir < 0 {
            if c == 0 {
                return false;
            }
            c - 1
        } else {
            if c >= LEVEL_COLS - 1 {
                return false;
            }
            c + 1
        };
        if self.board_active[r + 1][target_col] != TILE_BRICK {
            return false;
        }
        if self.board_active[r][target_col] != TILE_EMPTY {
            return false;
        }

        self.player.facing_right = dir > 0;
        self.dig = Some(DigState {
            dir,
            target_col,
            target_row: r + 1,
            step: 0,
        });
        self.sound_events.push(SoundEffect::Dig);
        self.continue_dig(assets);
        true
    }

    fn continue_dig(&mut self, assets: &Assets) {
        let Some(mut d) = self.dig else {
            return;
        };
        let r = self.player.row;
        let tc = d.target_col;
        let tr = d.target_row;

        // Re-check preconditions every tick (guard walking over target tile aborts dig!)
        if tr >= LEVEL_ROWS
            || self.board_active[tr][tc] != TILE_BRICK
            || self.board_active[r][tc] != TILE_EMPTY
        {
            self.dig = None;
            return;
        }

        self.nudge_player_x();
        self.nudge_player_y();

        self.player.anim_state = if d.step < 6 {
            if d.dir < 0 { 6 } else { 14 }
        } else if d.dir < 0 {
            0
        } else {
            8
        };
        self.check_player_guard_overlap(assets);
        if !self.alive {
            return;
        }

        if d.step < 12 {
            d.step += 1;
            self.dig = Some(d);
        } else {
            // Complete dig (`DROP_PLAYER_IN_HOLE` L6051–6093)
            self.dig = None;
            self.board_active[tr][tc] = TILE_EMPTY;
            // `board_static[tr][tc]` remains `TILE_BRICK`!
            if let Some(slot) = self.holes.iter_mut().find(|h| h.timer == 0) {
                slot.row = tr;
                slot.col = tc;
                slot.timer = HOLE_REFILL_TICKS;
            }
        }
    }

    /// Faithful `DRAW_PLAYER` pixel-overlap check (`SCREENS_DIFFER != 0 && didnt_pick_up_gold`).
    fn check_player_guard_overlap(&mut self, assets: &Assets) {
        if !self.didnt_pick_up_gold {
            return;
        }
        let px = self.player.col as i32 * SPRITE_W as i32 + X_SUB_PX[self.player.x_adj as usize];
        let py = self.player.row as i32 * SPRITE_H as i32 + Y_SUB_PX[self.player.y_adj as usize];
        let p_spr = &assets.sprites[player_sprite_id(self.player.anim_state)];

        for g in &self.guards {
            if g.resurrect_timer != 0 {
                continue;
            }
            // Standing/walking directly on top of a guard's head is always safe
            if g.row == self.player.row + 1 && g.y_adj >= 2 && self.player.y_adj <= 2 {
                continue;
            }
            let gx = g.col as i32 * SPRITE_W as i32 + X_SUB_PX[g.x_adj as usize];
            let gy = g.row as i32 * SPRITE_H as i32 + Y_SUB_PX[g.y_adj as usize];
            if (px - gx).abs() >= SPRITE_W as i32 || (py - gy).abs() >= SPRITE_H as i32 {
                continue;
            }
            let g_spr = &assets.sprites[guard_sprite_id(g.anim_state)];
            let x0 = px.max(gx);
            let y0 = py.max(gy);
            let x1 = (px + SPRITE_W as i32).min(gx + SPRITE_W as i32);
            let y1 = (py + SPRITE_H as i32).min(gy + SPRITE_H as i32);
            for y in y0..y1 {
                for x in x0..x1 {
                    if p_spr.pixel((x - px) as usize, (y - py) as usize)
                        && g_spr.pixel((x - gx) as usize, (y - gy) as usize)
                    {
                        self.alive = false;
                        return;
                    }
                }
            }
        }
    }

    // -------------------------------------------------------------------------
    // Escape Ladders & Timers (Hole Refill, Crushing, Guard Resurrections)
    // -------------------------------------------------------------------------

    fn enable_escape_ladders(&mut self) {
        let mut any_blocked = false;
        let mut revealed_now = false;
        for ladder in &mut self.escape_ladders {
            if ladder.revealed {
                continue;
            }
            let r = ladder.row;
            let c = ladder.col;
            if self.board_static[r][c] == TILE_EMPTY {
                self.board_static[r][c] = TILE_LADDER;
                if self.board_active[r][c] == TILE_EMPTY {
                    self.board_active[r][c] = TILE_LADDER;
                }
                ladder.revealed = true;
                revealed_now = true;
            } else {
                any_blocked = true;
            }
        }
        if revealed_now && !self.escape_sound_played {
            self.escape_sound_played = true;
            self.sound_events.push(SoundEffect::EscapeLadder);
        }
        if !any_blocked {
            self.escape_ladders_all_shown = true;
        }
    }

    fn handle_timers(&mut self) {
        // 1. Guard resurrections
        for gi in (0..self.guards.len()).rev() {
            if self.guards[gi].resurrect_timer == 0 {
                continue;
            }
            self.guards[gi].gold_timer = 127;
            self.guards[gi].resurrect_timer -= 1;
            if self.guards[gi].resurrect_timer == 0 {
                let r = self.guards[gi].row;
                let c = self.guards[gi].col;
                if self.board_active[r][c] == TILE_EMPTY {
                    self.board_active[r][c] = TILE_GUARD;
                    self.guards[gi].gold_timer = 0;
                    self.sound_events.push(SoundEffect::TrapOrRespawn);
                } else {
                    // Wait until cell is clear
                    self.guards[gi].resurrect_timer = 1;
                }
            }
        }

        // 2. Cycling respawn column (also acts as the game's sole RNG for guard gold drop!)
        self.resurrect_col = (self.resurrect_col + 1) % LEVEL_COLS;

        // 3. Active dug hole refill timers
        for hi in (0..MAX_HOLES).rev() {
            if self.holes[hi].timer == 0 {
                continue;
            }
            self.holes[hi].timer -= 1;
            if self.holes[hi].timer == 0 {
                let hr = self.holes[hi].row;
                let hc = self.holes[hi].col;
                let fg = self.board_active[hr][hc];
                match fg {
                    TILE_EMPTY => {
                        self.board_active[hr][hc] = TILE_BRICK;
                    }
                    TILE_PLAYER => {
                        self.alive = false;
                        self.board_active[hr][hc] = TILE_BRICK;
                    }
                    TILE_GOLD => {
                        self.gold_count = self.gold_count.saturating_sub(1);
                        self.board_active[hr][hc] = TILE_BRICK;
                    }
                    TILE_GUARD => {
                        self.board_active[hr][hc] = TILE_BRICK;
                        self.board_static[hr][hc] = TILE_BRICK;
                        if let Some(gi) = (0..self.guards.len())
                            .rev()
                            .find(|&i| self.guards[i].row == hr && self.guards[i].col == hc)
                        {
                            if self.guards[gi].gold_timer < 0 {
                                self.gold_count = self.gold_count.saturating_sub(1);
                            }
                            self.guards[gi].gold_timer = 127;

                            // Find empty background cell starting at row 1, col = resurrect_col
                            let mut rr = 1usize;
                            let mut rc = self.resurrect_col;
                            let mut attempts = 0;
                            while attempts < LEVEL_ROWS * LEVEL_COLS {
                                if self.board_static[rr][rc] == TILE_EMPTY {
                                    break;
                                }
                                rc += 1;
                                if rc >= LEVEL_COLS {
                                    rc = 0;
                                    rr += 1;
                                    if rr >= LEVEL_ROWS {
                                        rr = 1;
                                    }
                                }
                                attempts += 1;
                            }
                            self.resurrect_col = rc;
                            self.guards[gi].row = rr;
                            self.guards[gi].col = rc;
                            self.guards[gi].x_adj = 2;
                            self.guards[gi].y_adj = 2;
                            self.guards[gi].anim_state = 0;
                            self.guards[gi].resurrect_timer = GUARD_RESURRECT_TICKS;
                            self.add_score(75);
                            self.sound_events.push(SoundEffect::GuardKilled);
                        }
                    }
                    _ => {
                        self.board_active[hr][hc] = TILE_BRICK;
                    }
                }
            }
        }
    }

    // -------------------------------------------------------------------------
    // Guard Cadence, Falling, Trapping, Gold Drop & AI Pathfinding
    // -------------------------------------------------------------------------

    fn move_guards(&mut self) {
        if self.guards.is_empty() {
            return;
        }
        self.guard_phase = (self.guard_phase + 1) % 3;
        let mut pat = self.guard_patterns[self.guard_phase];
        while pat != 0 {
            if (pat & 1) != 0 {
                let gi = self.guard_next_idx % self.guards.len();
                self.guard_next_idx = (gi + 1) % self.guards.len();
                self.move_one_guard(gi);
                if !self.alive {
                    return;
                }
            }
            pat >>= 1;
        }
    }

    fn move_one_guard(&mut self, gi: usize) {
        // Resurrecting guard does nothing
        if self.guards[gi].resurrect_timer != 0 {
            return;
        }

        let mut skip_gravity = false;
        if self.guards[gi].gold_timer > 0 {
            self.guards[gi].gold_timer -= 1;
            let t = self.guards[gi].gold_timer;
            if t >= 13 {
                return; // sitting stationary in hole
            } else if (7..=12).contains(&t) {
                // Shaking animation (`GUARD_X_ADJ_TABLE[t - 7]`)
                self.guards[gi].x_adj = GUARD_SHAKE_X_ADJ[(t - 7) as usize];
                return;
            } else {
                // 0..=6: climbing out of hole & gravity immunity!
                skip_gravity = true;
            }
        }

        if !skip_gravity && self.check_guard_should_fall(gi) {
            self.guard_fall_step(gi);
            return;
        }

        let action = self.determine_guard_move(gi);
        match action {
            1 => self.try_guard_left(gi),
            2 => self.try_guard_right(gi),
            3 => self.try_guard_up(gi),
            4 => self.try_guard_down(gi),
            _ => {}
        }
    }

    fn check_guard_should_fall(&self, gi: usize) -> bool {
        let g = self.guards[gi];
        let bg = self.board_static[g.row][g.col];
        if bg == TILE_LADDER || (bg == TILE_ROPE && g.y_adj == 2) {
            return false;
        }
        if g.y_adj < 2 {
            return true;
        }
        if g.row >= LEVEL_ROWS - 1 {
            return false;
        }
        let fg_below = self.board_active[g.row + 1][g.col];
        if fg_below == TILE_EMPTY || fg_below == TILE_PLAYER {
            return true;
        }
        if fg_below == TILE_GUARD {
            return false;
        }
        let bg_below = self.board_static[g.row + 1][g.col];
        !matches!(bg_below, TILE_BRICK | TILE_STONE | TILE_LADDER)
    }

    fn guard_fall_step(&mut self, gi: usize) {
        self.nudge_guard_x(gi);
        self.guards[gi].anim_state = if self.guards[gi].facing_right { 13 } else { 6 };
        self.guards[gi].y_adj += 1;

        if self.guards[gi].y_adj >= 5 {
            let old_r = self.guards[gi].row;
            let c = self.guards[gi].col;
            self.restore_cell(old_r, c);
            let new_r = old_r + 1;
            self.guards[gi].row = new_r;
            self.guards[gi].y_adj = 0;

            if self.board_active[new_r][c] == TILE_PLAYER {
                self.alive = false;
            }
            // Step A: entering top of dug hole while carrying gold -> drop gold above hole
            if self.board_static[new_r][c] == TILE_BRICK && self.guards[gi].gold_timer < 0 {
                if self.board_static[old_r][c] == TILE_EMPTY {
                    self.board_static[old_r][c] = TILE_GOLD;
                    self.board_active[old_r][c] = TILE_GOLD;
                } else {
                    self.gold_count = self.gold_count.saturating_sub(1);
                }
                self.guards[gi].gold_timer = 0;
            }
            self.board_active[new_r][c] = TILE_GUARD;
        } else if self.guards[gi].y_adj == 2 {
            self.check_guard_gold_pickup(gi);
            // Step B: reaching center of dug hole -> trapped!
            let r = self.guards[gi].row;
            let c = self.guards[gi].col;
            if self.board_static[r][c] == TILE_BRICK {
                if self.guards[gi].gold_timer < 0 {
                    self.gold_count = self.gold_count.saturating_sub(1);
                }
                self.guards[gi].gold_timer = self.guard_trapped_start;
                self.add_score(75);
                self.sound_events.push(SoundEffect::TrapOrRespawn);
            }
        }
    }

    fn nudge_guard_x(&mut self, gi: usize) {
        if self.guards[gi].x_adj < 2 {
            self.guards[gi].x_adj += 1;
            self.check_guard_gold_pickup(gi);
        } else if self.guards[gi].x_adj > 2 {
            self.guards[gi].x_adj -= 1;
            self.check_guard_gold_pickup(gi);
        }
    }

    fn nudge_guard_y(&mut self, gi: usize) {
        if self.guards[gi].y_adj < 2 {
            self.guards[gi].y_adj += 1;
            self.check_guard_gold_pickup(gi);
        } else if self.guards[gi].y_adj > 2 {
            self.guards[gi].y_adj -= 1;
            self.check_guard_gold_pickup(gi);
        }
    }

    fn check_guard_gold_pickup(&mut self, gi: usize) {
        let g = self.guards[gi];
        if g.x_adj == 2
            && g.y_adj == 2
            && self.board_static[g.row][g.col] == TILE_GOLD
            && g.gold_timer >= 0
        {
            self.guards[gi].gold_timer = (0xFFu8.wrapping_sub(self.resurrect_col as u8)) as i8;
            self.board_static[g.row][g.col] = TILE_EMPTY;
        }
    }

    fn guard_try_drop_gold_on_cross(&mut self, gi: usize, old_r: usize, old_c: usize) {
        if self.guards[gi].gold_timer < 0 {
            self.guards[gi].gold_timer += 1;
            if self.guards[gi].gold_timer == 0 {
                if self.board_static[old_r][old_c] == TILE_EMPTY {
                    self.board_static[old_r][old_c] = TILE_GOLD;
                } else {
                    self.guards[gi].gold_timer = -1;
                }
            }
        }
    }

    fn try_guard_left(&mut self, gi: usize) {
        let g = self.guards[gi];
        if g.x_adj < 3 {
            if g.col == 0 {
                return;
            }
            let fg = self.board_active[g.row][g.col - 1];
            let bg = self.board_static[g.row][g.col - 1];
            if matches!(fg, TILE_GUARD | TILE_STONE | TILE_BRICK) || bg == TILE_TRAP {
                return;
            }
        }
        self.guards[gi].facing_right = false;
        self.nudge_guard_y(gi);
        self.guards[gi].x_adj -= 1;
        if self.guards[gi].x_adj < 0 {
            let r = self.guards[gi].row;
            let old_c = self.guards[gi].col;
            self.guard_try_drop_gold_on_cross(gi, r, old_c);
            self.restore_cell(r, old_c);
            let new_c = old_c - 1;
            self.guards[gi].col = new_c;
            self.guards[gi].x_adj = 4;
            if self.board_active[r][new_c] == TILE_PLAYER {
                self.alive = false;
            }
            self.board_active[r][new_c] = TILE_GUARD;
        } else {
            self.check_guard_gold_pickup(gi);
        }
        let r = self.guards[gi].row;
        let c = self.guards[gi].col;
        if self.board_static[r][c] == TILE_ROPE {
            self.guards[gi].anim_state = inc_anim(self.guards[gi].anim_state, 3, 5);
        } else {
            self.guards[gi].anim_state = inc_anim(self.guards[gi].anim_state, 0, 2);
        }
    }

    fn try_guard_right(&mut self, gi: usize) {
        let g = self.guards[gi];
        if g.x_adj >= 2 {
            if g.col >= LEVEL_COLS - 1 {
                return;
            }
            let fg = self.board_active[g.row][g.col + 1];
            let bg = self.board_static[g.row][g.col + 1];
            if matches!(fg, TILE_GUARD | TILE_STONE | TILE_BRICK) || bg == TILE_TRAP {
                return;
            }
        }
        self.guards[gi].facing_right = true;
        self.nudge_guard_y(gi);
        self.guards[gi].x_adj += 1;
        if self.guards[gi].x_adj >= 5 {
            let r = self.guards[gi].row;
            let old_c = self.guards[gi].col;
            self.guard_try_drop_gold_on_cross(gi, r, old_c);
            self.restore_cell(r, old_c);
            let new_c = old_c + 1;
            self.guards[gi].col = new_c;
            self.guards[gi].x_adj = 0;
            if self.board_active[r][new_c] == TILE_PLAYER {
                self.alive = false;
            }
            self.board_active[r][new_c] = TILE_GUARD;
        } else {
            self.check_guard_gold_pickup(gi);
        }
        let r = self.guards[gi].row;
        let c = self.guards[gi].col;
        if self.board_static[r][c] == TILE_ROPE {
            self.guards[gi].anim_state = inc_anim(self.guards[gi].anim_state, 10, 12);
        } else {
            self.guards[gi].anim_state = inc_anim(self.guards[gi].anim_state, 7, 9);
        }
    }

    fn try_guard_up(&mut self, gi: usize) {
        let g = self.guards[gi];
        if g.y_adj < 3 {
            if g.row == 0 {
                if self.guards[gi].gold_timer > 0 {
                    self.guards[gi].gold_timer += 1;
                }
                return;
            }
            let above = self.board_active[g.row - 1][g.col];
            if matches!(above, TILE_BRICK | TILE_STONE | TILE_TRAP | TILE_GUARD) {
                // `GUARD_DO_NOTHING` L7389: holds trapped guard in climb-out state!
                if self.guards[gi].gold_timer > 0 {
                    self.guards[gi].gold_timer += 1;
                }
                return;
            }
        }
        self.nudge_guard_x(gi);
        self.guards[gi].y_adj -= 1;
        if self.guards[gi].y_adj < 0 {
            let old_r = self.guards[gi].row;
            let c = self.guards[gi].col;
            self.guard_try_drop_gold_on_cross(gi, old_r, c);
            self.restore_cell(old_r, c);
            let new_r = old_r - 1;
            self.guards[gi].row = new_r;
            self.guards[gi].y_adj = 4;
            if self.board_active[new_r][c] == TILE_PLAYER {
                self.alive = false;
            }
            self.board_active[new_r][c] = TILE_GUARD;
        } else {
            self.check_guard_gold_pickup(gi);
        }
        self.guards[gi].anim_state = inc_anim(self.guards[gi].anim_state, 14, 15);
    }

    fn try_guard_down(&mut self, gi: usize) {
        let g = self.guards[gi];
        if g.y_adj >= 2 {
            if g.row >= LEVEL_ROWS - 1 {
                return;
            }
            let below = self.board_active[g.row + 1][g.col];
            if matches!(below, TILE_STONE | TILE_GUARD | TILE_BRICK) {
                return;
            }
        }
        self.nudge_guard_x(gi);
        self.guards[gi].y_adj += 1;
        if self.guards[gi].y_adj >= 5 {
            let old_r = self.guards[gi].row;
            let c = self.guards[gi].col;
            self.guard_try_drop_gold_on_cross(gi, old_r, c);
            self.restore_cell(old_r, c);
            let new_r = old_r + 1;
            self.guards[gi].row = new_r;
            self.guards[gi].y_adj = 0;
            if self.board_active[new_r][c] == TILE_PLAYER {
                self.alive = false;
            }
            self.board_active[new_r][c] = TILE_GUARD;
        } else {
            self.check_guard_gold_pickup(gi);
        }
        self.guards[gi].anim_state = inc_anim(self.guards[gi].anim_state, 14, 15);
    }

    /// Exact Douglas E. Smith guard pathfinding (`DETERMINE_GUARD_MOVE` L6984–8118).
    /// Returns: `0=NONE, 1=LEFT, 2=RIGHT, 3=UP, 4=DOWN`.
    fn determine_guard_move(&self, gi: usize) -> u8 {
        let g = self.guards[gi];
        let row = g.row;
        let col = g.col;

        // Step 0: climbing out of a dug hole
        if self.board_static[row][col] == TILE_BRICK && g.gold_timer > 0 {
            return 3; // UP
        }

        // Step 1: same-row direct chase
        if row == self.player.row && col != self.player.col {
            let step: i32 = if col < self.player.col { 1 } else { -1 };
            let mut c = col as i32;
            let mut clear = true;
            loop {
                c += step;
                let cu = c as usize;
                let bg = self.board_static[row][cu];
                if !(matches!(bg, TILE_LADDER | TILE_ROPE) || row == LEVEL_ROWS - 1) {
                    let bg_below = self.board_static[row + 1][cu];
                    if matches!(bg_below, TILE_EMPTY | TILE_TRAP) {
                        clear = false;
                        break;
                    }
                }
                if cu == self.player.col {
                    break;
                }
            }
            if clear {
                return if step > 0 { 2 } else { 1 };
            }
        }

        // Step 2: general horizontal limit + vertical candidate scan
        // Tie-break priority: DOWN > UP > LEFT > RIGHT
        let mut best_action = 0u8;
        let mut best_dist = 255usize;

        let (left_limit, right_limit) = self.guard_left_right_limits(col, row);

        // 2a. Check current column: DOWN then UP
        if row < LEVEL_ROWS - 1 && !matches!(self.board_static[row + 1][col], TILE_BRICK | TILE_STONE)
        {
            let cand_r = self.guard_find_candidate_row_below(col, row);
            let d = self.pseudo_distance(cand_r, col, col);
            if d < best_dist {
                best_dist = d;
                best_action = 4; // DOWN
            }
        }
        if row > 0 && self.board_static[row][col] == TILE_LADDER {
            let cand_r = self.guard_find_candidate_row_above(col, row);
            let d = self.pseudo_distance(cand_r, col, col);
            if d < best_dist {
                best_dist = d;
                best_action = 3; // UP
            }
        }

        // 2b. Scan left_limit .. col-1 (increasing) -> LEFT
        for c in left_limit..col {
            if row < LEVEL_ROWS - 1 && !matches!(self.board_static[row + 1][c], TILE_BRICK | TILE_STONE)
            {
                let cand_r = self.guard_find_candidate_row_below(c, row);
                let d = self.pseudo_distance(cand_r, c, col);
                if d < best_dist {
                    best_dist = d;
                    best_action = 1; // LEFT
                }
            }
            if row > 0 && self.board_static[row][c] == TILE_LADDER {
                let cand_r = self.guard_find_candidate_row_above(c, row);
                let d = self.pseudo_distance(cand_r, c, col);
                if d < best_dist {
                    best_dist = d;
                    best_action = 1; // LEFT
                }
            }
        }

        // 2c. Scan right_limit down to col+1 (decreasing) -> RIGHT
        for c in ((col + 1)..=right_limit).rev() {
            if row < LEVEL_ROWS - 1 && !matches!(self.board_static[row + 1][c], TILE_BRICK | TILE_STONE)
            {
                let cand_r = self.guard_find_candidate_row_below(c, row);
                let d = self.pseudo_distance(cand_r, c, col);
                if d < best_dist {
                    best_dist = d;
                    best_action = 2; // RIGHT
                }
            }
            if row > 0 && self.board_static[row][c] == TILE_LADDER {
                let cand_r = self.guard_find_candidate_row_above(c, row);
                let d = self.pseudo_distance(cand_r, c, col);
                if d < best_dist {
                    best_dist = d;
                    best_action = 2; // RIGHT
                }
            }
        }

        best_action
    }

    fn guard_left_right_limits(&self, col: usize, row: usize) -> (usize, usize) {
        let mut left = col;
        while left > 0 {
            let fg = self.board_active[row][left - 1];
            if matches!(fg, TILE_BRICK | TILE_STONE) {
                break;
            }
            if matches!(fg, TILE_LADDER | TILE_ROPE) || row == LEVEL_ROWS - 1 {
                left -= 1;
                continue;
            }
            let bg_below = self.board_static[row + 1][left - 1];
            if matches!(bg_below, TILE_BRICK | TILE_STONE | TILE_LADDER) {
                left -= 1;
                continue;
            }
            // Drop-off column is included, then stop
            left -= 1;
            break;
        }

        let mut right = col;
        while right < LEVEL_COLS - 1 {
            let fg = self.board_active[row][right + 1];
            if matches!(fg, TILE_BRICK | TILE_STONE) {
                break;
            }
            if matches!(fg, TILE_LADDER | TILE_ROPE) || row == LEVEL_ROWS - 1 {
                right += 1;
                continue;
            }
            let bg_below = self.board_static[row + 1][right + 1];
            if matches!(bg_below, TILE_BRICK | TILE_STONE | TILE_LADDER) {
                right += 1;
                continue;
            }
            right += 1;
            break;
        }
        (left, right)
    }

    #[inline]
    fn pseudo_distance(&self, cand_row: usize, cand_col: usize, guard_col: usize) -> usize {
        if cand_row == self.player.row {
            cand_col.abs_diff(guard_col)
        } else if cand_row < self.player.row {
            100 + (self.player.row - cand_row)
        } else {
            200 + (cand_row - self.player.row)
        }
    }

    fn guard_find_candidate_row_below(&self, c: usize, start_row: usize) -> usize {
        for r in start_row..(LEVEL_ROWS - 1) {
            if matches!(self.board_static[r + 1][c], TILE_BRICK | TILE_STONE) {
                return r;
            }
            if self.board_static[r][c] != TILE_EMPTY {
                let mut can_exit = false;
                if c > 0
                    && (self.board_static[r][c - 1] == TILE_ROPE
                        || matches!(
                            self.board_static[r + 1][c - 1],
                            TILE_BRICK | TILE_STONE | TILE_LADDER
                        ))
                {
                    can_exit = true;
                }
                if !can_exit
                    && c < LEVEL_COLS - 1
                    && (self.board_static[r][c + 1] == TILE_ROPE
                        || matches!(
                            self.board_static[r + 1][c + 1],
                            TILE_BRICK | TILE_STONE | TILE_LADDER
                        ))
                {
                    can_exit = true;
                }
                if can_exit && r >= self.player.row {
                    return r;
                }
            }
        }
        LEVEL_ROWS - 1
    }

    fn guard_find_candidate_row_above(&self, c: usize, start_row: usize) -> usize {
        let mut r = start_row;
        loop {
            if self.board_static[r][c] != TILE_LADDER {
                return r;
            }
            if r == 0 {
                return 0;
            }
            r -= 1;
            let mut can_exit = false;
            if c > 0
                && (self.board_static[r][c - 1] == TILE_ROPE
                    || matches!(
                        self.board_static[r + 1][c - 1],
                        TILE_BRICK | TILE_STONE | TILE_LADDER
                    ))
            {
                can_exit = true;
            }
            if !can_exit
                && c < LEVEL_COLS - 1
                && (self.board_static[r][c + 1] == TILE_ROPE
                    || matches!(
                        self.board_static[r + 1][c + 1],
                        TILE_BRICK | TILE_STONE | TILE_LADDER
                    ))
            {
                can_exit = true;
            }
            if can_exit && r <= self.player.row {
                return r;
            }
            if r == 0 {
                return 0;
            }
        }
    }

    // -------------------------------------------------------------------------
    // Rendering onto the 512x342 Classic Mac 1-bit Framebuffer
    // -------------------------------------------------------------------------

    pub fn render(&self, fb: &mut Framebuffer, assets: &Assets, hide_player: bool) {
        // Clear playfield interior
        fb.fill_rect(PLAY_X, PLAY_Y, 28 * SPRITE_W as i32, 16 * SPRITE_H as i32, false);

        // 1. Draw static / active tiles
        for r in 0..LEVEL_ROWS {
            for c in 0..LEVEL_COLS {
                let x = PLAY_X + (c * SPRITE_W) as i32;
                let y = PLAY_Y + (r * SPRITE_H) as i32;
                let bg = self.board_static[r][c];
                let fg = self.board_active[r][c];

                let (spr_id, tag) = match bg {
                    TILE_BRICK => {
                        if fg == TILE_BRICK {
                            (SPR_BRICK, ACCENT_BLUE)
                        } else {
                            // Dug hole (possibly regenerating)
                            if let Some(h) = self
                                .holes
                                .iter()
                                .find(|h| h.timer > 0 && h.row == r && h.col == c)
                            {
                                if h.timer <= 10 {
                                    (SPR_HOLE_REGEN_1, ACCENT_BLUE)
                                } else if h.timer <= 20 {
                                    (SPR_HOLE_REGEN_0, ACCENT_BLUE)
                                } else {
                                    (SPR_EMPTY, ACCENT_NONE)
                                }
                            } else {
                                (SPR_EMPTY, ACCENT_NONE)
                            }
                        }
                    }
                    TILE_STONE => (SPR_SOLID, ACCENT_STONE),
                    TILE_LADDER => (SPR_LADDER, ACCENT_WHITE),
                    TILE_ROPE => (crate::assets::SPR_BAR, ACCENT_WHITE),
                    TILE_TRAP => (SPR_BRICK, ACCENT_BLUE), // trapdoors look identical to bricks!
                    TILE_GOLD => (SPR_GOLD, ACCENT_GOLD),
                    _ => (SPR_EMPTY, ACCENT_NONE),
                };
                if spr_id != SPR_EMPTY {
                    fb.blit_sprite_copy_tagged(&assets.sprites[spr_id], x, y, tag);
                }
            }
        }

        // 2. Active digging animation (crumbling brick + debris sparks + laser beam)
        if let Some(d) = self.dig {
            let stage = ((d.step as usize) / 2).min(5);
            let bx = PLAY_X + (d.target_col * SPRITE_W) as i32;
            let by = PLAY_Y + (d.target_row * SPRITE_H) as i32;
            fb.blit_sprite_copy_tagged(&assets.sprites[SPR_DIG_BRICK[stage]], bx, by, ACCENT_BLUE);

            let sx = bx;
            let sy = PLAY_Y + ((d.target_row - 1) * SPRITE_H) as i32;
            let spark_id = if d.dir < 0 {
                SPR_DIG_SPARK_L[stage]
            } else {
                SPR_DIG_SPARK_R[stage]
            };
            fb.blit_laser_sprite(&assets.sprites[spark_id], sx, sy, d.step as usize);

            // While runner holds the dig blaster (steps 0..6), draw laser beam into the target brick
            if d.step < 6 {
                let px = PLAY_X
                    + self.player.col as i32 * SPRITE_W as i32
                    + X_SUB_PX[self.player.x_adj as usize];
                let py = PLAY_Y
                    + self.player.row as i32 * SPRITE_H as i32
                    + Y_SUB_PX[self.player.y_adj as usize];
                let gun_x = if d.dir < 0 { px + 2 } else { px + 15 };
                let gun_y = py + 10;
                let hit_x = bx + 9;
                let hit_y = by + 2 + (d.step as i32);
                fb.draw_laser_beam(gun_x, gun_y, hit_x, hit_y, d.step as usize);
            }
        }

        // 3. Guards (active or resurrecting egg)
        for g in &self.guards {
            let gx = PLAY_X + g.col as i32 * SPRITE_W as i32 + X_SUB_PX[g.x_adj as usize];
            let gy = PLAY_Y + g.row as i32 * SPRITE_H as i32 + Y_SUB_PX[g.y_adj as usize];
            if g.resurrect_timer > 0 {
                let spr_id = if g.resurrect_timer > 10 {
                    SPR_GUARD_REBORN[0]
                } else {
                    SPR_GUARD_REBORN[1]
                };
                fb.blit_sprite_halo_tagged(&assets.sprites[spr_id], gx, gy, ACCENT_ORANGE);
            } else {
                let spr_id = guard_sprite_id(g.anim_state);
                fb.blit_sprite_halo_tagged(&assets.sprites[spr_id], gx, gy, ACCENT_ORANGE);
            }
        }

        // 4. Player
        if !hide_player {
            let px =
                PLAY_X + self.player.col as i32 * SPRITE_W as i32 + X_SUB_PX[self.player.x_adj as usize];
            let py =
                PLAY_Y + self.player.row as i32 * SPRITE_H as i32 + Y_SUB_PX[self.player.y_adj as usize];
            let spr_id = player_sprite_id(self.player.anim_state);
            fb.blit_sprite_halo_tagged(&assets.sprites[spr_id], px, py, ACCENT_WHITE);
        }

        // 5. Classic Mac border, divider, and patterned status bar (`SCORE`, `MEN`, `LEVEL`)
        fb.fill_rect_tagged(0, PLAY_Y + 16 * SPRITE_H as i32 + 1, 512, 4, true, ACCENT_BLUE);
        fb.fill_rect(0, PLAY_Y + 16 * SPRITE_H as i32 + 5, 512, 46, false);

        let status_y = PLAY_Y + 16 * SPRITE_H as i32 + 13; // y = 307
        let score_str = format!("SCORE{:07}", self.score % 10_000_000);
        let men_str = format!("MEN{:03}", self.lives);
        let lvl_str = format!("LEVEL{:03}", self.level_num % 1000);

        fb.draw_mac_status_text(assets, &score_str, 4, status_y);
        fb.draw_mac_status_text(assets, &men_str, 232, status_y);
        fb.draw_mac_status_text(assets, &lvl_str, 356, status_y);
    }
}

#[inline]
fn inc_anim(state: u8, lower: u8, upper: u8) -> u8 {
    let next = state.wrapping_add(1);
    if next < lower || next > upper {
        lower
    } else {
        next
    }
}

pub fn player_sprite_id(anim_state: u8) -> usize {
    match anim_state {
        0 => SPR_PLAYER_RUN_L[0],
        1 => SPR_PLAYER_RUN_L[1],
        2 => SPR_PLAYER_RUN_L[2],
        3 => SPR_PLAYER_BAR_L[0],
        4 => SPR_PLAYER_BAR_L[1],
        5 => SPR_PLAYER_BAR_L[2],
        6 => SPR_PLAYER_DIG_L,
        7 => SPR_PLAYER_FALL_L,
        8 => SPR_PLAYER_RUN_R[0],
        9 => SPR_PLAYER_RUN_R[1],
        10 => SPR_PLAYER_RUN_R[2],
        11 => SPR_PLAYER_BAR_R[0],
        12 => SPR_PLAYER_BAR_R[1],
        13 => SPR_PLAYER_BAR_R[2],
        14 => SPR_PLAYER_DIG_R,
        15 => SPR_PLAYER_FALL_R,
        16 => SPR_PLAYER_CLIMB[0],
        _ => SPR_PLAYER_CLIMB[1],
    }
}

pub fn guard_sprite_id(anim_state: u8) -> usize {
    match anim_state {
        0 => SPR_GUARD_RUN_L[0],
        1 => SPR_GUARD_RUN_L[1],
        2 => SPR_GUARD_RUN_L[2],
        3 => SPR_GUARD_BAR_L[0],
        4 => SPR_GUARD_BAR_L[1],
        5 => SPR_GUARD_BAR_L[2],
        6 => SPR_GUARD_FALL_L,
        7 => SPR_GUARD_RUN_R[0],
        8 => SPR_GUARD_RUN_R[1],
        9 => SPR_GUARD_RUN_R[2],
        10 => SPR_GUARD_BAR_R[0],
        11 => SPR_GUARD_BAR_R[1],
        12 => SPR_GUARD_BAR_R[2],
        13 => SPR_GUARD_FALL_R,
        14 => SPR_GUARD_CLIMB[0],
        _ => SPR_GUARD_CLIMB[1],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_grid() -> [[u8; LEVEL_COLS]; LEVEL_ROWS] {
        let mut g = [[TILE_EMPTY; LEVEL_COLS]; LEVEL_ROWS];
        for c in 0..LEVEL_COLS {
            g[15][c] = TILE_BRICK;
        }
        g
    }

    #[test]
    fn all_150_levels_load_cleanly() {
        for lvl in 1..=150 {
            let eng = GameEngine::new(lvl);
            assert!(eng.player.col < LEVEL_COLS);
            assert!(eng.player.row < LEVEL_ROWS);
            assert_eq!(eng.board_active[eng.player.row][eng.player.col], TILE_PLAYER);
            assert!(eng.guards.len() <= MAX_GUARDS);
        }
    }

    #[test]
    fn level_1_matches_classic_layout() {
        let eng = GameEngine::new(1);
        assert_eq!(eng.gold_count, 6);
        assert_eq!(eng.guards.len(), 3);
        assert_eq!(eng.player.row, 14);
        assert_eq!(eng.player.col, 14);
        assert_eq!(eng.escape_ladders.len(), 4);
    }

    #[test]
    fn digging_opens_hole_and_refills_after_180_ticks() {
        let assets = Assets::load();
        let mut g = empty_grid();
        g[14][10] = TILE_PLAYER;
        g[14][2] = TILE_GOLD; // keep level open
        let mut eng = GameEngine::new(1);
        eng.load_grid(&g);

        // Start dig right -> opens (15, 11) after 13 ticks (steps 0..=12)
        let dig_in = FrameInput { dig_right: true, ..Default::default() };
        assert_eq!(eng.tick(dig_in, &assets), TickOutcome::Running);
        assert!(eng.dig.is_some());
        for _ in 0..11 {
            assert_eq!(eng.tick(FrameInput::default(), &assets), TickOutcome::Running);
            assert_eq!(eng.board_active[15][11], TILE_BRICK);
        }
        // 13th tick completes dig
        assert_eq!(eng.tick(FrameInput::default(), &assets), TickOutcome::Running);
        assert!(eng.dig.is_none());
        assert_eq!(eng.board_active[15][11], TILE_EMPTY);
        assert_eq!(eng.board_static[15][11], TILE_BRICK);
        // After step 12 in tick 13, handle_timers already decremented timer 180 -> 179
        assert_eq!(eng.holes[0].timer, 179);

        // Run 178 more ticks -> still open (timer == 1)
        for _ in 0..178 {
            eng.tick(FrameInput::default(), &assets);
        }
        assert_eq!(eng.board_active[15][11], TILE_EMPTY);
        assert_eq!(eng.holes[0].timer, 1);

        // Next tick refills it!
        eng.tick(FrameInput::default(), &assets);
        assert_eq!(eng.board_active[15][11], TILE_BRICK);
        assert_eq!(eng.holes[0].timer, 0);
    }

    #[test]
    fn guard_falls_into_hole_scores_75_shakes_and_climbs_out() {
        let assets = Assets::load();
        let mut g = empty_grid();
        g[14][10] = TILE_PLAYER;
        g[14][15] = TILE_GUARD;
        g[14][1] = TILE_GOLD;
        let mut eng = GameEngine::new(1);
        eng.load_grid(&g);

        // Manually open a hole at (15, 12)
        eng.board_active[15][12] = TILE_EMPTY;
        eng.holes[0] = Hole { row: 15, col: 12, timer: 180 };

        let mut saw_trapped = false;
        let mut saw_climbed_out = false;
        for _ in 0..160 {
            let out = eng.tick(FrameInput::default(), &assets);
            if out == TickOutcome::Died {
                break;
            }
            if eng.guards[0].row == 15 && eng.guards[0].col == 12 && eng.guards[0].gold_timer > 0 {
                saw_trapped = true;
            }
            if saw_trapped && eng.guards[0].row == 14 {
                saw_climbed_out = true;
                break;
            }
        }
        assert!(saw_trapped, "guard should walk into dug hole and become trapped");
        assert!(eng.score >= 75, "trapping guard should award 75 pts");
        assert!(saw_climbed_out, "guard should climb out of hole before refill");
    }

    #[test]
    fn player_can_stand_on_guard_head_and_collect_all_gold_to_reveal_escape() {
        let assets = Assets::load();
        let mut g = empty_grid();
        g[14][10] = TILE_PLAYER;
        g[14][11] = TILE_GOLD;
        g[0][10] = TILE_ESCAPE;
        g[1][10] = TILE_ESCAPE;
        let mut eng = GameEngine::new(1);
        eng.load_grid(&g);

        assert_eq!(eng.gold_count, 1);
        assert_eq!(eng.board_static[0][10], TILE_EMPTY);

        // Move right 5 ticks to reach col 11 center (x_adj == 2)
        let right = FrameInput { right: true, ..Default::default() };
        for _ in 0..5 {
            assert_eq!(eng.tick(right, &assets), TickOutcome::Running);
        }
        assert_eq!(eng.gold_count, 0);
        assert_eq!(eng.score, 250);
        assert_eq!(eng.board_static[0][10], TILE_LADDER);
        assert_eq!(eng.board_static[1][10], TILE_LADDER);
    }

    #[test]
    fn guard_drops_gold_above_dug_hole_and_crushing_respawns_at_row_1() {
        let assets = Assets::load();
        let mut g = empty_grid();
        g[14][2] = TILE_PLAYER;
        g[14][15] = TILE_GUARD;
        g[14][14] = TILE_GOLD;
        g[14][25] = TILE_GOLD;
        let mut eng = GameEngine::new(1);
        eng.load_grid(&g);

        // Open a hole at (15, 11) with a timer short enough to close while the guard is still trapped!
        eng.board_active[15][11] = TILE_EMPTY;
        eng.holes[0] = Hole { row: 15, col: 11, timer: 65 };

        let mut dropped_gold_above = false;
        let mut guard_respawned = false;
        for _ in 0..200 {
            let out = eng.tick(FrameInput::default(), &assets);
            assert_ne!(out, TickOutcome::Died);
            if eng.board_static[14][11] == TILE_GOLD {
                dropped_gold_above = true;
            }
            if eng.guards[0].resurrect_timer > 0 {
                assert_eq!(eng.guards[0].row, 1, "crushed guard must respawn at row 1");
                guard_respawned = true;
                break;
            }
        }
        assert!(dropped_gold_above, "guard carrying gold should drop gold above dug hole");
        assert!(guard_respawned, "closing brick should crush guard and trigger respawn");
        assert_eq!(eng.score, 150, "75 for trap + 75 for crush");
    }

    #[test]
    fn highscore_sorts_by_level_then_score() {
        let mut hs = crate::highscores::HighScoreTable::default();
        // Level 6 score 31075 is #1; Level 7 score 1000 must beat it!
        assert_eq!(hs.qualifies(7, 1000), Some(0));
        // Tie does not displace #1 (level 6, 31075)
        assert_eq!(hs.qualifies(6, 31075), Some(1));
        assert_eq!(hs.qualifies(6, 31076), Some(0));
        let idx = hs.qualifies(7, 1000).unwrap();
        hs.entries.insert(
            idx,
            crate::highscores::HighScoreEntry {
                initials: ['A', 'B', 'C'],
                level: 7,
                score: 1000,
            },
        );
        assert_eq!(hs.entries[0].initials_str(), "ABC");
    }
}
