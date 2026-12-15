//! Embedded 1984 Classic Macintosh Lode Runner assets & 150 canonical levels.

pub const LEVEL_COLS: usize = 28;
pub const LEVEL_ROWS: usize = 16;
pub const LEVEL_COUNT: usize = 150;
pub const LEVEL_BYTES: usize = 224; // 16 rows * 14 bytes/row (2 tiles/byte, low nibble first)

pub const SPRITE_W: usize = 18;
pub const SPRITE_H: usize = 17;
pub const SPRITE_COUNT: usize = 80;

pub const TITLE_W: usize = 416;
pub const TITLE_H: usize = 240;

pub const MAC_SPRITES_RAW: &[u8] = include_bytes!("../assets/mac_sprites_18x17.bin");
pub const TITLE_PICT_RAW: &[u8] = include_bytes!("../assets/title_416x240.bin");
pub const LEVELS_RAW: &[u8] = include_bytes!("../assets/levels_150.bin");

// Tile sprites
pub const SPR_EMPTY: usize = 0;
pub const SPR_BRICK: usize = 1;
pub const SPR_SOLID: usize = 2;
pub const SPR_LADDER: usize = 3;
pub const SPR_BAR: usize = 4;
pub const SPR_TRAP_EDITOR: usize = 5;
pub const SPR_ESCAPE_EDITOR: usize = 6;
pub const SPR_GOLD: usize = 7;

// Guard sprites (from CODE 1 table @ 0x1d16: 0..6 = LEFT, 7..13 = RIGHT, 14..15 = CLIMB)
pub const SPR_GUARD_RUN_L: [usize; 3] = [8, 10, 11];
pub const SPR_GUARD_BAR_L: [usize; 3] = [12, 13, 14];
pub const SPR_GUARD_FALL_L: usize = 15;
pub const SPR_GUARD_RUN_R: [usize; 3] = [16, 17, 18];
pub const SPR_GUARD_BAR_R: [usize; 3] = [19, 20, 21];
pub const SPR_GUARD_FALL_R: usize = 22;
pub const SPR_GUARD_CLIMB: [usize; 2] = [23, 24];
pub const SPR_GUARD_REBORN: [usize; 2] = [25, 26];

// Player sprites (from CODE 1 table @ 0x1f08: 0..7 = LEFT, 8..15 = RIGHT, 16..17 = CLIMB)
pub const SPR_PLAYER_RUN_L: [usize; 3] = [27, 28, 29];
pub const SPR_PLAYER_BAR_L: [usize; 3] = [30, 31, 32];
pub const SPR_PLAYER_DIG_L: usize = 33;
pub const SPR_PLAYER_FALL_L: usize = 34;
pub const SPR_PLAYER_RUN_R: [usize; 3] = [9, 35, 36];
pub const SPR_PLAYER_BAR_R: [usize; 3] = [37, 38, 39];
pub const SPR_PLAYER_DIG_R: usize = 40;
pub const SPR_PLAYER_FALL_R: usize = 41;
pub const SPR_PLAYER_CLIMB: [usize; 2] = [42, 43];

// Hole regeneration & digging animation sprites (from CODE 1 @ 0x1bbc / 0x1bd4)
pub const SPR_HOLE_REGEN_0: usize = 44;
pub const SPR_HOLE_REGEN_1: usize = 45;
pub const SPR_DIG_SPARK_L: [usize; 6] = [46, 47, 48, 52, 53, 54];
pub const SPR_DIG_SPARK_R: [usize; 6] = [49, 50, 51, 52, 53, 54];
pub const SPR_DIG_BRICK: [usize; 6] = [55, 56, 57, 58, 59, 60];

// Patterned Mac status-bar font (18x17 sprites)
pub const SPR_DIGIT_0: usize = 61; // 61..=70 are '0'..'9'
pub const SPR_CHAR_C: usize = 71;
pub const SPR_CHAR_E: usize = 72;
pub const SPR_CHAR_L: usize = 73;
pub const SPR_CHAR_M: usize = 74;
pub const SPR_CHAR_N: usize = 75;
pub const SPR_CHAR_O: usize = 76;
pub const SPR_CHAR_R: usize = 77;
pub const SPR_CHAR_S: usize = 78;
pub const SPR_CHAR_V: usize = 79;

/// Decoded 18x17 monochrome sprite (bit 31 = leftmost pixel x=0, bit 14 = rightmost pixel x=17).
#[derive(Clone, Copy)]
pub struct MacSprite {
    pub rows: [u32; SPRITE_H],
}

impl MacSprite {
    #[inline]
    pub fn pixel(&self, x: usize, y: usize) -> bool {
        ((self.rows[y] >> (31 - x)) & 1) != 0
    }
}

pub struct Assets {
    pub sprites: [MacSprite; SPRITE_COUNT],
}

impl Assets {
    pub fn load() -> Self {
        assert_eq!(MAC_SPRITES_RAW.len(), SPRITE_COUNT * SPRITE_H * 4);
        assert_eq!(LEVELS_RAW.len(), LEVEL_COUNT * LEVEL_BYTES);
        assert_eq!(TITLE_PICT_RAW.len(), (TITLE_W / 8) * TITLE_H);

        let mut sprites = [MacSprite { rows: [0; SPRITE_H] }; SPRITE_COUNT];
        for s in 0..SPRITE_COUNT {
            for r in 0..SPRITE_H {
                let off = (s * SPRITE_H + r) * 4;
                let w = u32::from_be_bytes([
                    MAC_SPRITES_RAW[off],
                    MAC_SPRITES_RAW[off + 1],
                    MAC_SPRITES_RAW[off + 2],
                    MAC_SPRITES_RAW[off + 3],
                ]);
                sprites[s].rows[r] = w;
            }
        }
        Self { sprites }
    }

    /// Unpack original embedded level `idx` (0..150) into a 16x28 grid of raw tile IDs (0..9).
    pub fn unpack_original_level(idx: usize) -> [[u8; LEVEL_COLS]; LEVEL_ROWS] {
        let level_idx = idx % LEVEL_COUNT;
        let base = level_idx * LEVEL_BYTES;
        Self::unpack_level_bytes(&LEVELS_RAW[base..base + LEVEL_BYTES])
    }

    /// Unpack a level, preferring a saved custom level override on disk if present.
    pub fn unpack_level(idx: usize) -> [[u8; LEVEL_COLS]; LEVEL_ROWS] {
        let level_idx = idx % LEVEL_COUNT;
        if let Some(custom) = Self::load_custom_level(level_idx) {
            return custom;
        }
        Self::unpack_original_level(level_idx)
    }

    pub fn unpack_level_bytes(bytes: &[u8]) -> [[u8; LEVEL_COLS]; LEVEL_ROWS] {
        let mut grid = [[0u8; LEVEL_COLS]; LEVEL_ROWS];
        for row in 0..LEVEL_ROWS {
            for pair in 0..(LEVEL_COLS / 2) {
                let b = bytes.get(row * 14 + pair).copied().unwrap_or(0);
                grid[row][pair * 2] = b & 0x0F;
                grid[row][pair * 2 + 1] = (b >> 4) & 0x0F;
            }
        }
        grid
    }

    pub fn pack_level_bytes(grid: &[[u8; LEVEL_COLS]; LEVEL_ROWS]) -> [u8; LEVEL_BYTES] {
        let mut out = [0u8; LEVEL_BYTES];
        for row in 0..LEVEL_ROWS {
            for pair in 0..(LEVEL_COLS / 2) {
                let lo = grid[row][pair * 2] & 0x0F;
                let hi = grid[row][pair * 2 + 1] & 0x0F;
                out[row * 14 + pair] = lo | (hi << 4);
            }
        }
        out
    }

    fn custom_level_path(idx: usize) -> Option<std::path::PathBuf> {
        let base = std::env::var_os("XDG_DATA_HOME")
            .map(std::path::PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".local/share"))
            })?;
        Some(
            base.join("loderunner")
                .join("levels")
                .join(format!("level_{:03}.bin", (idx % LEVEL_COUNT) + 1)),
        )
    }

    pub fn has_custom_level(idx: usize) -> bool {
        Self::custom_level_path(idx).is_some_and(|p| p.exists())
    }

    pub fn load_custom_level(idx: usize) -> Option<[[u8; LEVEL_COLS]; LEVEL_ROWS]> {
        let path = Self::custom_level_path(idx)?;
        let bytes = std::fs::read(path).ok()?;
        if bytes.len() < LEVEL_BYTES {
            return None;
        }
        Some(Self::unpack_level_bytes(&bytes[..LEVEL_BYTES]))
    }

    pub fn save_custom_level(
        idx: usize,
        grid: &[[u8; LEVEL_COLS]; LEVEL_ROWS],
    ) -> Result<std::path::PathBuf, String> {
        let path = Self::custom_level_path(idx)
            .ok_or_else(|| "Could not determine data directory".to_string())?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let packed = Self::pack_level_bytes(grid);
        std::fs::write(&path, packed).map_err(|e| e.to_string())?;
        Ok(path)
    }

    pub fn delete_custom_level(idx: usize) -> Result<(), String> {
        if let Some(path) = Self::custom_level_path(idx) {
            if path.exists() {
                std::fs::remove_file(path).map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }

    pub fn status_char_sprite(ch: char) -> Option<usize> {
        match ch {
            '0'..='9' => Some(SPR_DIGIT_0 + (ch as usize - '0' as usize)),
            'C' => Some(SPR_CHAR_C),
            'E' => Some(SPR_CHAR_E),
            'L' => Some(SPR_CHAR_L),
            'M' => Some(SPR_CHAR_M),
            'N' => Some(SPR_CHAR_N),
            'O' => Some(SPR_CHAR_O),
            'R' => Some(SPR_CHAR_R),
            'S' => Some(SPR_CHAR_S),
            'V' => Some(SPR_CHAR_V),
            _ => None,
        }
    }
}
