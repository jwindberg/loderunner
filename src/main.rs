//! Lode Runner (1983 Apple II / 1984 Classic Mac) — native cross-platform Rust recreation.
//!
//! Uses the same native stack as Beyond Dark Castle (`winit` + `softbuffer` + `cpal`):
//! - 512x342 Classic Mac 1-bit framebuffer with integer pixel scaling
//! - Authentic 1984 Mac 18x17 sprites, `PICT 256` title artwork, and 4-voice sound data
//! - Exact 1983 Douglas E. Smith gameplay rules, digging/regen, and guard AI

mod assets;
mod audio;
mod editor;
mod game;
mod highscores;
mod input;
mod mac_audio_data;
mod video;

use std::fs;
use std::num::NonZeroU32;
use std::rc::Rc;
use std::time::{Duration, Instant};

use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, KeyEvent, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::PhysicalKey;
use winit::window::{Window, WindowId};

use crate::assets::{Assets, TITLE_W};
use crate::audio::{AudioEngine, SoundEffect};
use crate::editor::{EditorAction, LevelEditor};
use crate::game::{FrameInput, GameEngine, TickOutcome};
use crate::highscores::HighScoreTable;
use crate::input::InputState;
use crate::video::{Framebuffer, Palette, PLAY_H, PLAY_W, PLAY_X, PLAY_Y, SCREEN_H, SCREEN_W};

/// Default window scale (2x = 1024x684 crisp Mac Plus window).
const DEFAULT_SCALE: u32 = 2;

/// Classic Apple II / Mac speed curve: `frame_period` in `0..=15`, default `6` (~16 Hz = 62 ms/tick).
fn tick_interval_ms(frame_period: u8) -> u64 {
    26 + (frame_period as u64) * 6
}

struct CliOpts {
    start_level: u16,
    open_editor: bool,
    screenshot: Option<String>,
    screenshot_title: bool,
    screenshot_highscores: bool,
    palette: Palette,
}

impl CliOpts {
    fn parse() -> Self {
        let mut opts = Self {
            start_level: 1,
            open_editor: false,
            screenshot: None,
            screenshot_title: false,
            screenshot_highscores: false,
            palette: Palette::ClassicMac,
        };
        let mut args = std::env::args().skip(1);
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--level" | "-l" => {
                    if let Some(v) = args.next() {
                        if let Ok(n) = v.parse::<u16>() {
                            opts.start_level = n.clamp(1, 150);
                        }
                    }
                }
                "--editor" => {
                    opts.open_editor = true;
                }
                "--screenshot" => {
                    opts.screenshot = args.next();
                }
                "--title" => {
                    opts.screenshot_title = true;
                }
                "--highscores" => {
                    opts.screenshot_highscores = true;
                }
                "--color" | "--apple2" => {
                    opts.palette = Palette::AppleIIColor;
                }
                "--dark" => {
                    opts.palette = Palette::DarkMode;
                }
                "--green" => {
                    opts.palette = Palette::GreenPhosphor;
                }
                "--amber" => {
                    opts.palette = Palette::AmberPhosphor;
                }
                "--help" | "-h" => {
                    println!(
                        "Lode Runner (Classic Mac / Apple II Rust Recreation)\n\
                         \n\
                         Options:\n\
                           -l, --level N         Start at level N (1..150)\n\
                           --editor              Open built-in Level Editor\n\
                           --color/--dark/--green/--amber  Select initial palette\n\
                           --screenshot PATH     Render headless PPM screenshot and exit\n\
                           --title               With --screenshot, capture title screen\n\
                           --highscores          With --screenshot, capture high scores\n\
                         \n\
                         Controls:\n\
                           Arrows / WASD / IJKL  Move & climb\n\
                           Z / Q / U             Dig left\n\
                           X / E / O             Dig right\n\
                           P / Esc               Pause\n\
                           R / Ctrl+A            Retry level (costs 1 life)\n\
                           E (Title / Pause)     Open Level Editor\n\
                           [ / ]                 Previous / Next level\n\
                           - / +                 Decrease / Increase game speed\n\
                           C / F2                Cycle color palette\n\
                           M                     Mute / Unmute audio\n\
                           H                     View High Scores"
                    );
                    std::process::exit(0);
                }
                _ => {}
            }
        }
        opts
    }
}

#[derive(Clone, Debug)]
enum AppMode {
    Title {
        selected_level: u16,
        blink: u32,
    },
    IrisClose {
        step: u8, // 0..=18 -> radius 1.0 down to 0.0
        next_action: IrisNext,
    },
    IrisOpen {
        step: u8, // 0..=18 -> radius 0.0 up to 1.0
    },
    LevelReady {
        blink: u32,
    },
    Playing,
    LevelClear {
        ticks_left: u8, // 15 steps of +100 = +1500 bonus!
        step_accum: u8,
    },
    DiedPause {
        ticks_left: u8,
    },
    GameOver {
        ticks: u32,
    },
    EnterInitials {
        chars: Vec<char>,
        blink: u32,
    },
    HighScores {
        return_to_game: bool,
        highlight_idx: Option<usize>,
    },
    Editor,
}

#[derive(Clone, Copy, Debug)]
enum IrisNext {
    ReloadCurrent,
    AdvanceNext,
}

struct LodeRunnerApp {
    assets: Assets,
    audio: AudioEngine,
    fb: Framebuffer,
    engine: GameEngine,
    editor: Option<LevelEditor>,
    playtesting_editor: bool,
    highscores: HighScoreTable,
    mode: AppMode,
    paused: bool,
    palette: Palette,
    frame_period: u8,
    toast: Option<(String, u32)>,
    input: InputState,
    next_tick: Instant,
    window: Option<Rc<Window>>,
    surface: Option<softbuffer::Surface<Rc<Window>, Rc<Window>>>,
    win_w: u32,
    win_h: u32,
}

impl LodeRunnerApp {
    fn new(opts: &CliOpts, headless: bool) -> Self {
        let assets = Assets::load();
        let audio = if headless {
            AudioEngine::new_silent()
        } else {
            AudioEngine::new()
        };
        let highscores = HighScoreTable::load();
        let engine = GameEngine::new(opts.start_level);
        let (mode, editor) = if opts.open_editor {
            (
                AppMode::Editor,
                Some(LevelEditor::open(opts.start_level.saturating_sub(1) as usize)),
            )
        } else if opts.start_level > 1 && !opts.screenshot_title {
            (AppMode::IrisOpen { step: 0 }, None)
        } else {
            (
                AppMode::Title {
                    selected_level: opts.start_level,
                    blink: 0,
                },
                None,
            )
        };

        let app = Self {
            assets,
            audio,
            fb: Framebuffer::new(),
            engine,
            editor,
            playtesting_editor: false,
            highscores,
            mode,
            paused: false,
            palette: opts.palette,
            frame_period: 6,
            toast: None,
            input: InputState::default(),
            next_tick: Instant::now(),
            window: None,
            surface: None,
            win_w: SCREEN_W as u32 * DEFAULT_SCALE,
            win_h: SCREEN_H as u32 * DEFAULT_SCALE,
        };
        if !headless {
            if matches!(app.mode, AppMode::Title { .. }) {
                app.audio.play(SoundEffect::TitleFanfare);
            }
        }
        app
    }

    fn show_toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), 45));
    }

    fn current_tick_duration(&self) -> Duration {
        match self.mode {
            AppMode::IrisClose { .. } | AppMode::IrisOpen { .. } => Duration::from_millis(24),
            AppMode::LevelClear { .. } => Duration::from_millis(75),
            AppMode::Editor => Duration::from_millis(16), // 60 Hz snappy mouse painting!
            AppMode::Title { .. }
            | AppMode::LevelReady { .. }
            | AppMode::GameOver { .. }
            | AppMode::EnterInitials { .. }
            | AppMode::HighScores { .. } => Duration::from_millis(33),
            AppMode::Playing | AppMode::DiedPause { .. } => {
                Duration::from_millis(tick_interval_ms(self.frame_period))
            }
        }
    }

    fn step(&mut self) {
        if let Some((_, ref mut t)) = self.toast {
            if *t > 0 {
                *t -= 1;
            } else {
                self.toast = None;
            }
        }

        // Global shortcuts (except while typing initials or inside editor)
        let suppress_global = matches!(self.mode, AppMode::EnterInitials { .. } | AppMode::Editor);
        if !suppress_global {
            if self.input.mute_pressed {
                let muted = self.audio.toggle_mute();
                self.show_toast(if muted { "AUDIO MUTED" } else { "AUDIO ON" });
            }
            if self.input.palette_pressed {
                self.palette = self.palette.next();
                self.show_toast(format!("PALETTE: {}", self.palette.name().to_uppercase()));
            }
            if self.input.speed_up_pressed && self.frame_period > 0 {
                self.frame_period -= 1;
                self.show_toast(format!("SPEED: {} (FASTER)", 15 - self.frame_period));
            }
            if self.input.speed_down_pressed && self.frame_period < 15 {
                self.frame_period += 1;
                self.show_toast(format!("SPEED: {} (SLOWER)", 15 - self.frame_period));
            }
        } else if matches!(self.mode, AppMode::Editor) {
            if self.input.palette_pressed {
                self.palette = self.palette.next();
                self.show_toast(format!("PALETTE: {}", self.palette.name().to_uppercase()));
            }
            if self.input.mute_pressed && !self.input.modifiers.control_key() {
                let muted = self.audio.toggle_mute();
                self.show_toast(if muted { "AUDIO MUTED" } else { "AUDIO ON" });
            }
        }

        match self.mode.clone() {
            AppMode::Title {
                mut selected_level,
                blink,
            } => {
                if self.input.prev_level_pressed {
                    selected_level = if selected_level <= 1 { 150 } else { selected_level - 1 };
                } else if self.input.skip_level_pressed {
                    selected_level = if selected_level >= 150 { 1 } else { selected_level + 1 };
                } else if self.input.editor_pressed {
                    self.audio.stop_all();
                    self.playtesting_editor = false;
                    self.editor = Some(LevelEditor::open(selected_level.saturating_sub(1) as usize));
                    self.mode = AppMode::Editor;
                    self.input.consume_one_shots();
                    return;
                } else if self.input.high_scores_pressed {
                    self.mode = AppMode::HighScores {
                        return_to_game: false,
                        highlight_idx: None,
                    };
                    self.input.consume_one_shots();
                    return;
                } else if self.input.confirm_pressed {
                    self.audio.stop_all();
                    self.engine = GameEngine::new(selected_level);
                    self.paused = false;
                    self.mode = AppMode::IrisOpen { step: 0 };
                    self.input.consume_one_shots();
                    return;
                }
                self.mode = AppMode::Title {
                    selected_level,
                    blink: blink.wrapping_add(1),
                };
            }

            AppMode::IrisClose { step, next_action } => {
                if step >= 18 {
                    match next_action {
                        IrisNext::ReloadCurrent => self.engine.load_current_level(),
                        IrisNext::AdvanceNext => self.engine.advance_to_next_level(),
                    }
                    self.mode = AppMode::IrisOpen { step: 0 };
                } else {
                    self.mode = AppMode::IrisClose {
                        step: step + 1,
                        next_action,
                    };
                }
            }

            AppMode::IrisOpen { step } => {
                if step >= 18 {
                    self.mode = AppMode::LevelReady { blink: 0 };
                } else {
                    self.mode = AppMode::IrisOpen { step: step + 1 };
                }
            }

            AppMode::LevelReady { blink } => {
                if self.input.skip_level_pressed {
                    self.engine.skip_level(1);
                    self.show_toast(format!("LEVEL {}", self.engine.level_num));
                    self.mode = AppMode::IrisOpen { step: 0 };
                } else if self.input.prev_level_pressed {
                    self.engine.skip_level(-1);
                    self.show_toast(format!("LEVEL {}", self.engine.level_num));
                    self.mode = AppMode::IrisOpen { step: 0 };
                } else if self.input.high_scores_pressed {
                    self.mode = AppMode::HighScores {
                        return_to_game: true,
                        highlight_idx: None,
                    };
                } else if self.input.escape_pressed {
                    if self.playtesting_editor {
                        self.playtesting_editor = false;
                        self.audio.stop_all();
                        self.mode = AppMode::Editor;
                    } else {
                        self.mode = AppMode::Title {
                            selected_level: self.engine.level_num.clamp(1, 150),
                            blink: 0,
                        };
                    }
                } else if self.input.any_game_key_pressed
                    || self.input.left
                    || self.input.right
                    || self.input.up
                    || self.input.down
                {
                    self.mode = AppMode::Playing;
                    // Immediately process the first movement tick so controls feel snappy!
                    self.run_gameplay_tick();
                } else {
                    self.mode = AppMode::LevelReady {
                        blink: blink.wrapping_add(1),
                    };
                }
            }

            AppMode::Playing => {
                if self.playtesting_editor && self.input.escape_pressed {
                    self.audio.stop_all();
                    self.paused = false;
                    self.playtesting_editor = false;
                    self.mode = AppMode::Editor;
                } else if self.input.escape_pressed || self.input.pause_pressed {
                    self.paused = !self.paused;
                    if self.paused {
                        self.audio.stop_fall();
                    }
                } else if self.paused && self.input.editor_pressed {
                    self.paused = false;
                    self.playtesting_editor = false;
                    self.audio.stop_all();
                    self.editor = Some(LevelEditor::open(self.engine.disk_level_idx));
                    self.mode = AppMode::Editor;
                } else if self.input.high_scores_pressed {
                    self.audio.stop_fall();
                    self.mode = AppMode::HighScores {
                        return_to_game: true,
                        highlight_idx: None,
                    };
                } else if !self.playtesting_editor && self.input.skip_level_pressed {
                    self.audio.stop_fall();
                    self.engine.skip_level(1);
                    self.show_toast(format!("LEVEL {}", self.engine.level_num));
                    self.mode = AppMode::IrisOpen { step: 0 };
                } else if !self.playtesting_editor && self.input.prev_level_pressed {
                    self.audio.stop_fall();
                    self.engine.skip_level(-1);
                    self.show_toast(format!("LEVEL {}", self.engine.level_num));
                    self.mode = AppMode::IrisOpen { step: 0 };
                } else if self.input.suicide_pressed {
                    self.paused = false;
                    if self.playtesting_editor {
                        if let Some(ref ed) = self.editor {
                            self.engine.load_grid(&ed.grid);
                            self.mode = AppMode::LevelReady { blink: 0 };
                        }
                    } else {
                        self.trigger_death();
                    }
                } else if !self.paused {
                    self.run_gameplay_tick();
                }
            }

            AppMode::Editor => {
                if let Some(mut ed) = self.editor.take() {
                    let action = ed.step(&self.input);
                    self.editor = Some(ed);
                    match action {
                        EditorAction::None => {}
                        EditorAction::Toast(msg) => self.show_toast(msg),
                        EditorAction::TestPlay { level_idx, grid } => {
                            self.audio.stop_all();
                            self.engine = GameEngine::new((level_idx + 1) as u16);
                            self.engine.high_score_eligible = false;
                            self.engine.load_grid(&grid);
                            self.paused = false;
                            self.playtesting_editor = true;
                            self.mode = AppMode::IrisOpen { step: 0 };
                        }
                        EditorAction::Exit => {
                            let lvl = self
                                .editor
                                .as_ref()
                                .map(|e| (e.level_idx + 1) as u16)
                                .unwrap_or(1);
                            self.editor = None;
                            self.playtesting_editor = false;
                            self.mode = AppMode::Title {
                                selected_level: lvl,
                                blink: 0,
                            };
                        }
                    }
                }
            }

            AppMode::LevelClear {
                ticks_left,
                step_accum,
            } => {
                if ticks_left == 0 {
                    if self.playtesting_editor {
                        self.playtesting_editor = false;
                        self.show_toast("TEST LEVEL CLEARED!");
                        self.mode = AppMode::Editor;
                    } else {
                        self.mode = AppMode::IrisClose {
                            step: 0,
                            next_action: IrisNext::AdvanceNext,
                        };
                    }
                } else {
                    // 15 iterations of +100 = +1500 classic level bonus
                    self.engine.add_score(100);
                    self.mode = AppMode::LevelClear {
                        ticks_left: ticks_left - 1,
                        step_accum: step_accum + 1,
                    };
                }
            }

            AppMode::DiedPause { ticks_left } => {
                if ticks_left == 0 {
                    if self.playtesting_editor {
                        self.playtesting_editor = false;
                        self.mode = AppMode::Editor;
                    } else if self.engine.lives > 0 {
                        self.mode = AppMode::IrisClose {
                            step: 0,
                            next_action: IrisNext::ReloadCurrent,
                        };
                    } else {
                        self.audio.play(SoundEffect::GameOver);
                        self.mode = AppMode::GameOver { ticks: 0 };
                    }
                } else {
                    self.mode = AppMode::DiedPause {
                        ticks_left: ticks_left - 1,
                    };
                }
            }

            AppMode::GameOver { ticks } => {
                if ticks > 45 && (self.input.confirm_pressed || self.input.escape_pressed) {
                    if self.engine.high_score_eligible
                        && self
                            .highscores
                            .qualifies(self.engine.level_num, self.engine.score)
                            .is_some()
                    {
                        self.mode = AppMode::EnterInitials {
                            chars: Vec::new(),
                            blink: 0,
                        };
                    } else {
                        self.mode = AppMode::HighScores {
                            return_to_game: false,
                            highlight_idx: None,
                        };
                    }
                } else {
                    self.mode = AppMode::GameOver { ticks: ticks + 1 };
                }
            }

            AppMode::EnterInitials { mut chars, blink } => {
                if self.input.backspace_pressed {
                    chars.pop();
                }
                for ch in self.input.text_chars.clone() {
                    if chars.len() < 3 {
                        chars.push(ch);
                    }
                }
                if self.input.confirm_pressed && !chars.is_empty() {
                    let initials = [
                        *chars.first().unwrap_or(&' '),
                        *chars.get(1).unwrap_or(&' '),
                        *chars.get(2).unwrap_or(&' '),
                    ];
                    let idx =
                        self.highscores
                            .insert(initials, self.engine.level_num, self.engine.score);
                    self.audio.play_song(4);
                    self.mode = AppMode::HighScores {
                        return_to_game: false,
                        highlight_idx: idx,
                    };
                } else {
                    self.mode = AppMode::EnterInitials {
                        chars,
                        blink: blink.wrapping_add(1),
                    };
                }
            }

            AppMode::HighScores {
                return_to_game,
                highlight_idx: _,
            } => {
                if self.input.confirm_pressed || self.input.escape_pressed || self.input.high_scores_pressed
                {
                    if return_to_game {
                        self.mode = AppMode::Playing;
                    } else {
                        self.audio.play(SoundEffect::TitleFanfare);
                        self.mode = AppMode::Title {
                            selected_level: 1,
                            blink: 0,
                        };
                    }
                }
            }
        }

        self.input.consume_one_shots();
    }

    fn run_gameplay_tick(&mut self) {
        let fi = FrameInput {
            up: self.input.up,
            down: self.input.down,
            left: self.input.left,
            right: self.input.right,
            dig_left: self.input.dig_left_pressed || self.input.dig_left_held,
            dig_right: self.input.dig_right_pressed || self.input.dig_right_held,
        };
        let outcome = self.engine.tick(fi, &self.assets);
        if self.engine.stop_fall_sound {
            self.audio.stop_fall();
        }
        for &sfx in &self.engine.sound_events {
            self.audio.play(sfx);
        }

        match outcome {
            TickOutcome::Running => {}
            TickOutcome::Died => self.trigger_death(),
            TickOutcome::LevelCleared => {
                self.audio.stop_fall();
                self.audio.play(SoundEffect::LevelComplete);
                self.mode = AppMode::LevelClear {
                    ticks_left: 15,
                    step_accum: 0,
                };
            }
        }
    }

    fn trigger_death(&mut self) {
        self.audio.stop_fall();
        self.audio.play(SoundEffect::Death);
        self.engine.lives = self.engine.lives.saturating_sub(1);
        self.mode = AppMode::DiedPause { ticks_left: 22 };
    }

    fn render(&mut self) {
        self.fb.clear(false);

        // Classic Mac top menu/header bar (y = 0..20)
        self.draw_mac_menubar();

        match &self.mode {
            AppMode::Title {
                selected_level,
                blink,
            } => {
                let tx = (SCREEN_W as i32 - TITLE_W as i32) / 2;
                self.fb.blit_title_pict(tx, 26);

                self.fb.fill_rect(28, 272, 456, 62, false);
                self.fb.stroke_rect(28, 272, 456, 62, true);
                self.fb.stroke_rect(30, 274, 452, 58, true);

                if (blink / 14) % 2 == 0 {
                    self.fb
                        .draw_text_centered("PRESS ENTER OR SPACE TO START", 282, true);
                }
                self.fb.draw_text_centered(
                    &format!("LEVEL: {:03} ([ / ])   E: EDITOR   H: HIGH SCORES", selected_level),
                    298,
                    true,
                );
                self.fb.draw_text_centered(
                    "MOVE: ARROWS/WASD   DIG: Z/X OR Q/E   PAUSE: P   PALETTE: C",
                    314,
                    true,
                );
            }

            AppMode::IrisClose { step, .. } => {
                self.engine.render(&mut self.fb, &self.assets, false);
                let frac = 1.0 - (*step as f32 / 18.0);
                self.fb.apply_iris_mask(frac);
            }

            AppMode::IrisOpen { step } => {
                self.engine.render(&mut self.fb, &self.assets, false);
                let frac = *step as f32 / 18.0;
                self.fb.apply_iris_mask(frac);
            }

            AppMode::LevelReady { blink } => {
                // Classic blinking player sprite waiting for first move!
                let hide_player = (blink / 8) % 2 == 1;
                self.engine.render(&mut self.fb, &self.assets, hide_player);
                // Small unobtrusive ready banner in top bar
                self.fb.fill_rect(176, 4, 160, 12, false);
                self.fb.draw_text_centered("READY - MOVE TO BEGIN", 7, true);
            }

            AppMode::Playing => {
                self.engine.render(&mut self.fb, &self.assets, false);
                if self.paused {
                    self.draw_modal_box(
                        "PAUSED",
                        &[
                            "PRESS P OR ESC TO RESUME",
                            "E: LEVEL EDITOR   R: RETRY   H: SCORES",
                            "C: PALETTE   M: MUTE   -/+: SPEED",
                        ],
                    );
                }
            }

            AppMode::Editor => {
                if let Some(ref ed) = self.editor {
                    ed.render(&mut self.fb, &self.assets);
                }
            }

            AppMode::LevelClear { .. } => {
                self.engine.render(&mut self.fb, &self.assets, false);
                self.draw_modal_box(
                    &format!("LEVEL {} CLEARED!", self.engine.level_num),
                    &["BONUS +1500   EXTRA MAN +1"],
                );
            }

            AppMode::DiedPause { .. } => {
                self.engine.render(&mut self.fb, &self.assets, false);
                self.draw_modal_box(
                    if self.engine.lives > 0 {
                        "CAUGHT!"
                    } else {
                        "OUT OF MEN!"
                    },
                    &[&format!("MEN REMAINING: {}", self.engine.lives)],
                );
            }

            AppMode::GameOver { .. } => {
                self.engine.render(&mut self.fb, &self.assets, true);
                self.draw_modal_box(
                    "GAME OVER",
                    &[
                        &format!(
                            "FINAL SCORE: {:07}   LEVEL: {:03}",
                            self.engine.score, self.engine.level_num
                        ),
                        "PRESS ENTER OR SPACE TO CONTINUE",
                    ],
                );
            }

            AppMode::EnterInitials { chars, blink } => {
                self.engine.render(&mut self.fb, &self.assets, true);
                let mut disp = String::new();
                for i in 0..3 {
                    if let Some(&ch) = chars.get(i) {
                        disp.push(ch);
                    } else if i == chars.len() && (blink / 10) % 2 == 0 {
                        disp.push('_');
                    } else {
                        disp.push('.');
                    }
                    if i < 2 {
                        disp.push(' ');
                    }
                }
                self.draw_modal_box(
                    "NEW HIGH SCORE!",
                    &[
                        &format!(
                            "LEVEL {:03}   SCORE {:08}",
                            self.engine.level_num, self.engine.score
                        ),
                        &format!("ENTER INITIALS: [ {} ]", disp),
                        "TYPE 3 LETTERS AND PRESS ENTER",
                    ],
                );
            }

            AppMode::HighScores { highlight_idx, .. } => {
                self.fb.stroke_rect(44, 34, 424, 286, true);
                self.fb.stroke_rect(46, 36, 420, 282, true);
                self.fb.fill_rect(48, 38, 416, 22, true);
                self.fb
                    .draw_text_centered("LODE RUNNER HALL OF FAME", 46, false);

                self.fb
                    .draw_text("RANK   INITIALS    LEVEL      SCORE", 96, 72, true);
                self.fb.fill_rect(72, 84, 368, 2, true);

                for i in 0..10 {
                    let y = 96 + (i as i32) * 19;
                    let is_hl = *highlight_idx == Some(i);
                    if is_hl {
                        self.fb.fill_rect(72, y - 4, 368, 15, true);
                    }
                    let line = if let Some(e) = self.highscores.entries.get(i) {
                        format!(
                            " {:2}.      {}       {:03}     {:08}",
                            i + 1,
                            e.initials_str(),
                            e.level,
                            e.score
                        )
                    } else {
                        format!(" {:2}.      ---       ---     --------", i + 1)
                    };
                    self.fb.draw_text(&line, 96, y, !is_hl);
                }
                self.fb
                    .draw_text_centered("PRESS ENTER, SPACE, OR ESC TO RETURN", 298, true);
            }
        }

        // Playfield outer border during gameplay screens
        if !matches!(self.mode, AppMode::Title { .. } | AppMode::HighScores { .. }) {
            self.fb
                .stroke_rect(PLAY_X - 1, PLAY_Y - 1, PLAY_W + 2, PLAY_H + 2, true);
        }

        // Transient toast banner
        if let Some((ref msg, _)) = self.toast {
            let w = (msg.len() as i32) * 6 + 16;
            let x = (SCREEN_W as i32 - w) / 2;
            self.fb.fill_rect(x, 26, w, 15, true);
            self.fb.draw_text(msg, x + 8, 30, false);
        }
    }

    fn draw_mac_menubar(&mut self) {
        self.fb.fill_rect(0, 0, SCREEN_W as i32, 19, false);
        self.fb.fill_rect(0, 19, SCREEN_W as i32, 2, true);
        let left_title = if matches!(self.mode, AppMode::Editor) {
            "LODE RUNNER - LEVEL EDITOR  ([/] LVL  U:UNDO  ESC:EXIT)"
        } else if self.playtesting_editor {
            "LODE RUNNER - TEST PLAY  (ESC: BACK TO EDITOR)"
        } else {
            "LODE RUNNER"
        };
        self.fb.draw_text(left_title, 8, 6, true);
        if !matches!(self.mode, AppMode::Editor) {
            let right_info = format!(
                "{}  {}",
                if self.audio.is_muted() { "MUTE" } else { "SND" },
                self.palette.name().to_uppercase()
            );
            let rx = SCREEN_W as i32 - (right_info.len() as i32) * 6 - 8;
            self.fb.draw_text(&right_info, rx, 6, true);
        }
    }

    fn draw_modal_box(&mut self, title: &str, lines: &[&str]) {
        let box_w = 340;
        let box_h = 38 + (lines.len() as i32) * 16;
        let bx = (SCREEN_W as i32 - box_w) / 2;
        let by = PLAY_Y + (PLAY_H - box_h) / 2;

        // Drop shadow (classic Mac dialog look!)
        self.fb.fill_rect(bx + 4, by + 4, box_w, box_h, true);
        self.fb.fill_rect(bx, by, box_w, box_h, false);
        self.fb.stroke_rect(bx, by, box_w, box_h, true);
        self.fb.stroke_rect(bx + 2, by + 2, box_w - 4, box_h - 4, true);

        self.fb.fill_rect(bx + 3, by + 3, box_w - 6, 17, true);
        self.fb.draw_text_centered(title, by + 8, false);

        for (i, line) in lines.iter().enumerate() {
            self.fb
                .draw_text_centered(line, by + 28 + (i as i32) * 16, true);
        }
    }

    fn present(&mut self) {
        let Some(surface) = self.surface.as_mut() else {
            return;
        };
        let w = self.win_w.max(1);
        let h = self.win_h.max(1);
        let Ok(mut buf) = surface.buffer_mut() else {
            return;
        };
        self.fb
            .present_to_xrgb(&mut buf, w as usize, h as usize, self.palette);
        let _ = buf.present();
    }
}

impl ApplicationHandler for LodeRunnerApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("Lode Runner (Classic Mac / Rust)")
            .with_inner_size(LogicalSize::new(
                SCREEN_W as u32 * DEFAULT_SCALE,
                SCREEN_H as u32 * DEFAULT_SCALE,
            ))
            .with_min_inner_size(LogicalSize::new(SCREEN_W as u32, SCREEN_H as u32));

        let window = Rc::new(
            event_loop
                .create_window(attrs)
                .expect("failed to create window"),
        );
        let size = window.inner_size();
        self.win_w = size.width.max(1);
        self.win_h = size.height.max(1);

        let context = softbuffer::Context::new(window.clone()).expect("softbuffer context");
        let mut surface = softbuffer::Surface::new(&context, window.clone()).expect("surface");
        let _ = surface.resize(
            NonZeroU32::new(self.win_w).unwrap(),
            NonZeroU32::new(self.win_h).unwrap(),
        );

        self.window = Some(window);
        self.surface = Some(surface);
        self.next_tick = Instant::now();
        self.render();
        self.present();
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Focused(false) => {
                self.input.clear_all();
            }
            WindowEvent::Resized(size) => {
                self.win_w = size.width.max(1);
                self.win_h = size.height.max(1);
                if let Some(surface) = self.surface.as_mut() {
                    let _ = surface.resize(
                        NonZeroU32::new(self.win_w).unwrap(),
                        NonZeroU32::new(self.win_h).unwrap(),
                    );
                }
                self.present();
            }
            WindowEvent::ModifiersChanged(mods) => {
                self.input.modifiers = mods.state();
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(code),
                        state,
                        repeat,
                        ..
                    },
                ..
            } => {
                let pressed = state == ElementState::Pressed;
                // Ignore OS auto-repeat on one-shot keys; allow held state updates
                if !repeat || !pressed {
                    self.input.on_key(code, pressed);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.input.mouse_fb = Framebuffer::window_to_fb_coords(
                    position.x,
                    position.y,
                    self.win_w as usize,
                    self.win_h as usize,
                );
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let pressed = state == ElementState::Pressed;
                match button {
                    MouseButton::Left => {
                        self.input.mouse_left_held = pressed;
                        if pressed {
                            self.input.mouse_left_pressed = true;
                        }
                    }
                    MouseButton::Right => {
                        self.input.mouse_right_held = pressed;
                        if pressed {
                            self.input.mouse_right_pressed = true;
                        }
                    }
                    _ => {}
                }
            }
            WindowEvent::RedrawRequested => {
                self.render();
                self.present();
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let now = Instant::now();
        if now >= self.next_tick {
            self.step();
            self.render();
            self.present();
            let dt = self.current_tick_duration();
            self.next_tick = now + dt;
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(self.next_tick));
    }
}

fn write_ppm(fb: &Framebuffer, palette: Palette, path: &str) -> Result<(), String> {
    let mut xrgb = vec![0u32; SCREEN_W * SCREEN_H];
    fb.present_to_xrgb(&mut xrgb, SCREEN_W, SCREEN_H, palette);
    let mut ppm = format!("P6\n{SCREEN_W} {SCREEN_H}\n255\n").into_bytes();
    ppm.reserve(SCREEN_W * SCREEN_H * 3);
    for px in xrgb {
        ppm.push(((px >> 16) & 0xFF) as u8);
        ppm.push(((px >> 8) & 0xFF) as u8);
        ppm.push((px & 0xFF) as u8);
    }
    fs::write(path, ppm).map_err(|e| format!("write {path}: {e}"))
}

fn main() {
    let opts = CliOpts::parse();

    if let Some(ref out_path) = opts.screenshot {
        let mut app = LodeRunnerApp::new(&opts, true);
        if opts.open_editor {
            app.editor = Some(LevelEditor::open(opts.start_level.saturating_sub(1) as usize));
            app.mode = AppMode::Editor;
        } else if opts.screenshot_title {
            app.mode = AppMode::Title {
                selected_level: opts.start_level,
                blink: 0,
            };
        } else if opts.screenshot_highscores {
            app.mode = AppMode::HighScores {
                return_to_game: false,
                highlight_idx: Some(0),
            };
        } else {
            app.mode = AppMode::Playing;
        }
        app.render();
        if let Err(e) = write_ppm(&app.fb, app.palette, out_path) {
            eprintln!("Screenshot failed: {e}");
            std::process::exit(1);
        }
        println!("Wrote screenshot to {out_path}");
        return;
    }

    let event_loop = EventLoop::new().expect("failed to create event loop");
    let mut app = LodeRunnerApp::new(&opts, false);
    event_loop.run_app(&mut app).expect("event loop failed");
}
