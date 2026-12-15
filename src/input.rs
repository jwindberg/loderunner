//! Keyboard input state for Lode Runner.

use winit::keyboard::{KeyCode, ModifiersState};

#[derive(Default, Clone, Debug)]
pub struct InputState {
    pub left: bool,
    pub right: bool,
    pub up: bool,
    pub down: bool,
    pub dig_left_held: bool,
    pub dig_right_held: bool,

    // One-shot / edge-triggered events consumed each simulation tick
    pub dig_left_pressed: bool,
    pub dig_right_pressed: bool,
    pub any_game_key_pressed: bool,
    pub confirm_pressed: bool,
    pub escape_pressed: bool,
    pub pause_pressed: bool,
    pub suicide_pressed: bool,
    pub skip_level_pressed: bool,
    pub prev_level_pressed: bool,
    pub high_scores_pressed: bool,
    pub speed_up_pressed: bool,
    pub speed_down_pressed: bool,
    pub mute_pressed: bool,
    pub palette_pressed: bool,
    pub text_chars: Vec<char>,
    pub backspace_pressed: bool,

    // Editor-specific edge triggers & mouse state
    pub editor_pressed: bool,
    pub test_play_pressed: bool,
    pub save_pressed: bool,
    pub clear_pressed: bool,
    pub restore_orig_pressed: bool,
    pub undo_pressed: bool,
    pub digit_pressed: Option<u8>,
    pub step_left: bool,
    pub step_right: bool,
    pub step_up: bool,
    pub step_down: bool,
    pub delete_pressed: bool,

    pub mouse_fb: Option<(i32, i32)>,
    pub mouse_left_held: bool,
    pub mouse_right_held: bool,
    pub mouse_left_pressed: bool,
    pub mouse_right_pressed: bool,

    pub modifiers: ModifiersState,
}

impl InputState {
    pub fn on_key(&mut self, code: KeyCode, pressed: bool) {
        let ctrl = self.modifiers.control_key();

        // Update continuous held state
        match code {
            KeyCode::ArrowLeft | KeyCode::KeyA | KeyCode::KeyJ => self.left = pressed,
            KeyCode::ArrowRight | KeyCode::KeyD | KeyCode::KeyL => self.right = pressed,
            KeyCode::ArrowUp | KeyCode::KeyW | KeyCode::KeyI => self.up = pressed,
            KeyCode::ArrowDown | KeyCode::KeyS | KeyCode::KeyK => self.down = pressed,
            KeyCode::KeyZ | KeyCode::KeyQ | KeyCode::KeyU => self.dig_left_held = pressed,
            KeyCode::KeyX | KeyCode::KeyE | KeyCode::KeyO => self.dig_right_held = pressed,
            _ => {}
        }

        if !pressed {
            return;
        }

        // Ctrl shortcuts (classic Apple II / Mac)
        if ctrl {
            match code {
                KeyCode::KeyA => {
                    self.suicide_pressed = true;
                    return;
                }
                KeyCode::KeyN | KeyCode::Digit6 => {
                    self.skip_level_pressed = true;
                    return;
                }
                KeyCode::KeyP => {
                    self.prev_level_pressed = true;
                    return;
                }
                KeyCode::KeyS => {
                    self.save_pressed = true;
                    self.mute_pressed = true;
                    return;
                }
                KeyCode::KeyZ => {
                    self.undo_pressed = true;
                    return;
                }
                _ => {}
            }
        }

        match code {
            KeyCode::ArrowLeft | KeyCode::KeyA | KeyCode::KeyJ => {
                if code == KeyCode::ArrowLeft {
                    self.step_left = true;
                }
                self.any_game_key_pressed = true;
            }
            KeyCode::ArrowRight | KeyCode::KeyD | KeyCode::KeyL => {
                if code == KeyCode::ArrowRight {
                    self.step_right = true;
                }
                self.any_game_key_pressed = true;
            }
            KeyCode::ArrowUp | KeyCode::KeyW | KeyCode::KeyI => {
                if code == KeyCode::ArrowUp {
                    self.step_up = true;
                }
                self.any_game_key_pressed = true;
            }
            KeyCode::ArrowDown | KeyCode::KeyS | KeyCode::KeyK => {
                if code == KeyCode::ArrowDown {
                    self.step_down = true;
                }
                self.any_game_key_pressed = true;
                if code == KeyCode::KeyS {
                    self.save_pressed = true;
                }
            }
            KeyCode::KeyZ | KeyCode::KeyQ | KeyCode::KeyU => {
                self.dig_left_pressed = true;
                self.any_game_key_pressed = true;
                if code == KeyCode::KeyU {
                    self.undo_pressed = true;
                }
            }
            KeyCode::KeyX | KeyCode::KeyE | KeyCode::KeyO => {
                self.dig_right_pressed = true;
                self.any_game_key_pressed = true;
                match code {
                    KeyCode::KeyE => self.editor_pressed = true,
                    KeyCode::KeyX => self.clear_pressed = true,
                    KeyCode::KeyO => self.restore_orig_pressed = true,
                    _ => {}
                }
            }
            KeyCode::KeyT => {
                self.test_play_pressed = true;
            }
            KeyCode::Digit0 | KeyCode::Numpad0 => self.digit_pressed = Some(0),
            KeyCode::Digit1 | KeyCode::Numpad1 => self.digit_pressed = Some(1),
            KeyCode::Digit2 | KeyCode::Numpad2 => self.digit_pressed = Some(2),
            KeyCode::Digit3 | KeyCode::Numpad3 => self.digit_pressed = Some(3),
            KeyCode::Digit4 | KeyCode::Numpad4 => self.digit_pressed = Some(4),
            KeyCode::Digit5 | KeyCode::Numpad5 => self.digit_pressed = Some(5),
            KeyCode::Digit6 | KeyCode::Numpad6 => self.digit_pressed = Some(6),
            KeyCode::Digit7 | KeyCode::Numpad7 => self.digit_pressed = Some(7),
            KeyCode::Digit8 | KeyCode::Numpad8 => self.digit_pressed = Some(8),
            KeyCode::Digit9 | KeyCode::Numpad9 => self.digit_pressed = Some(9),
            KeyCode::Delete => self.delete_pressed = true,
            KeyCode::Enter | KeyCode::Space => {
                self.confirm_pressed = true;
                self.any_game_key_pressed = true;
            }
            KeyCode::Escape => {
                self.escape_pressed = true;
            }
            KeyCode::KeyP => {
                self.pause_pressed = true;
            }
            KeyCode::KeyR => {
                self.suicide_pressed = true;
            }
            KeyCode::BracketRight => {
                self.skip_level_pressed = true;
            }
            KeyCode::BracketLeft => {
                self.prev_level_pressed = true;
            }
            KeyCode::KeyH => {
                self.high_scores_pressed = true;
            }
            KeyCode::Equal | KeyCode::NumpadAdd => {
                self.speed_up_pressed = true;
            }
            KeyCode::Minus | KeyCode::NumpadSubtract => {
                self.speed_down_pressed = true;
            }
            KeyCode::KeyM => {
                self.mute_pressed = true;
            }
            KeyCode::KeyC | KeyCode::F2 => {
                self.palette_pressed = true;
            }
            KeyCode::Backspace => {
                self.backspace_pressed = true;
            }
            _ => {}
        }

        // Capture uppercase letters/space/dot for high-score initials entry
        if let Some(ch) = keycode_to_initial_char(code) {
            self.text_chars.push(ch);
        }
    }

    pub fn consume_one_shots(&mut self) {
        self.dig_left_pressed = false;
        self.dig_right_pressed = false;
        self.any_game_key_pressed = false;
        self.confirm_pressed = false;
        self.escape_pressed = false;
        self.pause_pressed = false;
        self.suicide_pressed = false;
        self.skip_level_pressed = false;
        self.prev_level_pressed = false;
        self.high_scores_pressed = false;
        self.speed_up_pressed = false;
        self.speed_down_pressed = false;
        self.mute_pressed = false;
        self.palette_pressed = false;
        self.text_chars.clear();
        self.backspace_pressed = false;
        self.editor_pressed = false;
        self.test_play_pressed = false;
        self.save_pressed = false;
        self.clear_pressed = false;
        self.restore_orig_pressed = false;
        self.undo_pressed = false;
        self.digit_pressed = None;
        self.step_left = false;
        self.step_right = false;
        self.step_up = false;
        self.step_down = false;
        self.delete_pressed = false;
        self.mouse_left_pressed = false;
        self.mouse_right_pressed = false;
    }

    pub fn clear_all(&mut self) {
        self.left = false;
        self.right = false;
        self.up = false;
        self.down = false;
        self.dig_left_held = false;
        self.dig_right_held = false;
        self.mouse_left_held = false;
        self.mouse_right_held = false;
        self.consume_one_shots();
    }
}

fn keycode_to_initial_char(code: KeyCode) -> Option<char> {
    Some(match code {
        KeyCode::KeyA => 'A',
        KeyCode::KeyB => 'B',
        KeyCode::KeyC => 'C',
        KeyCode::KeyD => 'D',
        KeyCode::KeyE => 'E',
        KeyCode::KeyF => 'F',
        KeyCode::KeyG => 'G',
        KeyCode::KeyH => 'H',
        KeyCode::KeyI => 'I',
        KeyCode::KeyJ => 'J',
        KeyCode::KeyK => 'K',
        KeyCode::KeyL => 'L',
        KeyCode::KeyM => 'M',
        KeyCode::KeyN => 'N',
        KeyCode::KeyO => 'O',
        KeyCode::KeyP => 'P',
        KeyCode::KeyQ => 'Q',
        KeyCode::KeyR => 'R',
        KeyCode::KeyS => 'S',
        KeyCode::KeyT => 'T',
        KeyCode::KeyU => 'U',
        KeyCode::KeyV => 'V',
        KeyCode::KeyW => 'W',
        KeyCode::KeyX => 'X',
        KeyCode::KeyY => 'Y',
        KeyCode::KeyZ => 'Z',
        KeyCode::Space => ' ',
        KeyCode::Period => '.',
        _ => return None,
    })
}
