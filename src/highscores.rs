//! High score table (10 entries, sorted by level desc then score desc, persisted to disk).

use std::fs;
use std::path::PathBuf;

pub const MAX_HIGH_SCORES: usize = 10;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HighScoreEntry {
    pub initials: [char; 3],
    pub level: u16,
    pub score: u32,
}

impl HighScoreEntry {
    pub fn initials_str(&self) -> String {
        self.initials.iter().collect()
    }
}

#[derive(Clone, Debug)]
pub struct HighScoreTable {
    pub entries: Vec<HighScoreEntry>,
}

impl Default for HighScoreTable {
    /// Original 1983 Lode Runner default high-score entries (`HI_SCORE_DATA`).
    fn default() -> Self {
        Self {
            entries: vec![
                HighScoreEntry { initials: ['R', 'L', 'P'], level: 6, score: 31075 },
                HighScoreEntry { initials: [' ', ' ', ' '], level: 5, score: 28125 },
                HighScoreEntry { initials: [' ', ' ', ' '], level: 2, score: 17425 },
                HighScoreEntry { initials: [' ', ' ', ' '], level: 1, score: 5425 },
                HighScoreEntry { initials: [' ', ' ', ' '], level: 1, score: 1975 },
                HighScoreEntry { initials: [' ', ' ', ' '], level: 1, score: 1500 },
            ],
        }
    }
}

impl HighScoreTable {
    fn save_path() -> Option<PathBuf> {
        let base = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))?;
        Some(base.join("loderunner").join("highscores.txt"))
    }

    pub fn load() -> Self {
        let Some(path) = Self::save_path() else {
            return Self::default();
        };
        let Ok(text) = fs::read_to_string(&path) else {
            return Self::default();
        };
        let mut entries = Vec::new();
        for line in text.lines() {
            let parts: Vec<&str> = line.split('\t').collect();
            if parts.len() != 3 {
                continue;
            }
            let mut chars = parts[0].chars();
            let initials = [
                chars.next().unwrap_or(' '),
                chars.next().unwrap_or(' '),
                chars.next().unwrap_or(' '),
            ];
            if let (Ok(level), Ok(score)) = (parts[1].parse::<u16>(), parts[2].parse::<u32>()) {
                if level > 0 && score > 0 {
                    entries.push(HighScoreEntry {
                        initials,
                        level,
                        score,
                    });
                }
            }
        }
        if entries.is_empty() {
            Self::default()
        } else {
            entries.truncate(MAX_HIGH_SCORES);
            Self { entries }
        }
    }

    pub fn save(&self) {
        let Some(path) = Self::save_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let mut out = String::new();
        for e in &self.entries {
            out.push_str(&format!("{}\t{}\t{}\n", e.initials_str(), e.level, e.score));
        }
        let _ = fs::write(path, out);
    }

    /// Faithful 1983 sorting rule (`RECORD_HI_SCORE_DATA_TO_DISK`):
    /// Primary key = `level` (descending), secondary key = `score` (descending).
    /// Strictly greater (`>`) displaces an entry; ties do not displace.
    pub fn qualifies(&self, level: u16, score: u32) -> Option<usize> {
        if score == 0 || level == 0 {
            return None;
        }
        for (i, e) in self.entries.iter().enumerate() {
            if (level, score) > (e.level, e.score) {
                return Some(i);
            }
        }
        if self.entries.len() < MAX_HIGH_SCORES {
            Some(self.entries.len())
        } else {
            None
        }
    }

    pub fn insert(&mut self, initials: [char; 3], level: u16, score: u32) -> Option<usize> {
        let idx = self.qualifies(level, score)?;
        self.entries.insert(
            idx,
            HighScoreEntry {
                initials,
                level,
                score,
            },
        );
        self.entries.truncate(MAX_HIGH_SCORES);
        self.save();
        Some(idx)
    }
}
