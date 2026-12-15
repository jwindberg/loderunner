//! Classic Macintosh Sound Driver software synthesizer over `cpal`.
//!
//! Synthesizes:
//! - Authentic `SWSynthRec` square-wave SFX extracted from Mac Lode Runner (`CODE 1`)
//! - Authentic `FTSoundRec` 4-voice wavetable fanfares extracted from Mac Lode Runner (`CODE 1`)
//!
//! Gracefully degrades to silent mode if no audio device is available.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

use crate::mac_audio_data::{
    FOUR_VOICE_SONGS, SFX_DEATH_OR_TRAP, SFX_DIG, SFX_ESCAPE_LADDER, SFX_FALL, SFX_GOLD, WAVE_TABLE,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundEffect {
    Dig,
    Gold,
    Fall,
    EscapeLadder,
    TrapOrRespawn,
    Death,
    LevelComplete,
    TitleFanfare,
    GameOver,
    GuardKilled,
}

struct ActiveClip {
    samples: Arc<Vec<f32>>,
    pos: usize,
    gain: f32,
    tag: u8, // allows interrupting looping/fall sounds cleanly
}

const TAG_NORMAL: u8 = 0;
const TAG_FALL: u8 = 1;
const TAG_MUSIC: u8 = 2;

pub struct AudioEngine {
    clips: Arc<Mutex<Vec<ActiveClip>>>,
    output_rate: RefCell<f64>,
    stream: RefCell<Option<cpal::Stream>>,
    stream_failed: Arc<AtomicBool>,
    muted: RefCell<bool>,
}

impl AudioEngine {
    pub fn new() -> Self {
        let clips: Arc<Mutex<Vec<ActiveClip>>> = Arc::new(Mutex::new(Vec::new()));
        let stream_failed = Arc::new(AtomicBool::new(false));
        let (stream, output_rate) = Self::open_stream(&clips, &stream_failed);
        Self {
            clips,
            output_rate: RefCell::new(output_rate),
            stream: RefCell::new(stream),
            stream_failed,
            muted: RefCell::new(false),
        }
    }

    pub fn new_silent() -> Self {
        Self {
            clips: Arc::new(Mutex::new(Vec::new())),
            output_rate: RefCell::new(44100.0),
            stream: RefCell::new(None),
            stream_failed: Arc::new(AtomicBool::new(false)),
            muted: RefCell::new(true),
        }
    }

    pub fn toggle_mute(&self) -> bool {
        let mut m = self.muted.borrow_mut();
        *m = !*m;
        if *m {
            if let Ok(mut list) = self.clips.lock() {
                list.clear();
            }
        }
        *m
    }

    pub fn is_muted(&self) -> bool {
        *self.muted.borrow()
    }

    fn ensure_stream(&self) {
        if self.stream_failed.swap(false, Ordering::Relaxed) {
            let (stream, rate) = Self::open_stream(&self.clips, &self.stream_failed);
            *self.stream.borrow_mut() = stream;
            *self.output_rate.borrow_mut() = rate;
        }
    }

    pub fn stop_fall(&self) {
        if let Ok(mut list) = self.clips.lock() {
            list.retain(|c| c.tag != TAG_FALL);
        }
    }

    pub fn stop_all(&self) {
        if let Ok(mut list) = self.clips.lock() {
            list.clear();
        }
    }

    pub fn play(&self, sfx: SoundEffect) {
        if *self.muted.borrow() {
            return;
        }
        self.ensure_stream();
        let sr = *self.output_rate.borrow();

        let (samples, gain, tag) = match sfx {
            SoundEffect::Dig => (synth_sw_sfx(SFX_DIG, sr), 0.20, TAG_NORMAL),
            SoundEffect::Gold => (synth_sw_sfx(SFX_GOLD, sr), 0.25, TAG_NORMAL),
            SoundEffect::Fall => (synth_sw_sfx(SFX_FALL, sr), 0.16, TAG_FALL),
            SoundEffect::EscapeLadder => (synth_sw_sfx(SFX_ESCAPE_LADDER, sr), 0.22, TAG_NORMAL),
            SoundEffect::TrapOrRespawn => (synth_sw_sfx(SFX_DEATH_OR_TRAP, sr), 0.22, TAG_NORMAL),
            SoundEffect::GuardKilled => (synth_sw_sfx(SFX_GOLD, sr * 0.7), 0.24, TAG_NORMAL),
            SoundEffect::Death => (synth_four_voice(FOUR_VOICE_SONGS[2], sr), 0.26, TAG_MUSIC),
            SoundEffect::LevelComplete => {
                (synth_four_voice(FOUR_VOICE_SONGS[0], sr), 0.26, TAG_MUSIC)
            }
            SoundEffect::TitleFanfare => {
                (synth_four_voice(FOUR_VOICE_SONGS[1], sr), 0.24, TAG_MUSIC)
            }
            SoundEffect::GameOver => (synth_four_voice(FOUR_VOICE_SONGS[3], sr), 0.26, TAG_MUSIC),
        };

        if let Ok(mut list) = self.clips.lock() {
            if tag == TAG_FALL || tag == TAG_MUSIC {
                list.retain(|c| c.tag != tag);
            }
            if list.len() > 8 {
                list.remove(0);
            }
            list.push(ActiveClip {
                samples: Arc::new(samples),
                pos: 0,
                gain,
                tag,
            });
        }
    }

    pub fn play_song(&self, index: usize) {
        if *self.muted.borrow() || FOUR_VOICE_SONGS.is_empty() {
            return;
        }
        self.ensure_stream();
        let sr = *self.output_rate.borrow();
        let song = FOUR_VOICE_SONGS[index % FOUR_VOICE_SONGS.len()];
        let samples = synth_four_voice(song, sr);
        if let Ok(mut list) = self.clips.lock() {
            list.retain(|c| c.tag != TAG_MUSIC);
            list.push(ActiveClip {
                samples: Arc::new(samples),
                pos: 0,
                gain: 0.25,
                tag: TAG_MUSIC,
            });
        }
    }

    fn open_stream(
        clips: &Arc<Mutex<Vec<ActiveClip>>>,
        stream_failed: &Arc<AtomicBool>,
    ) -> (Option<cpal::Stream>, f64) {
        let host = cpal::default_host();
        let Some(device) = host.default_output_device() else {
            return (None, 44100.0);
        };
        let Ok(config) = device.default_output_config() else {
            return (None, 44100.0);
        };

        let output_rate = config.sample_rate().0 as f64;
        let channels = config.channels() as usize;
        let clips_cb = Arc::clone(clips);
        let failed_cb = Arc::clone(stream_failed);

        let err_fn = move |err| {
            eprintln!("audio stream error (will auto-recover): {err}");
            failed_cb.store(true, Ordering::Relaxed);
        };

        let stream = match config.sample_format() {
            cpal::SampleFormat::F32 => device
                .build_output_stream(
                    &config.into(),
                    move |data: &mut [f32], _| mix_into_f32(data, channels, &clips_cb),
                    err_fn,
                    None,
                )
                .ok(),
            cpal::SampleFormat::I16 => {
                let mut scratch = Vec::<f32>::new();
                device
                    .build_output_stream(
                        &config.into(),
                        move |data: &mut [i16], _| {
                            if scratch.len() < data.len() {
                                scratch.resize(data.len(), 0.0);
                            }
                            mix_into_f32(&mut scratch[..data.len()], channels, &clips_cb);
                            for (o, &s) in data.iter_mut().zip(scratch.iter()) {
                                *o = (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
                            }
                        },
                        err_fn,
                        None,
                    )
                    .ok()
            }
            cpal::SampleFormat::U16 => {
                let mut scratch = Vec::<f32>::new();
                device
                    .build_output_stream(
                        &config.into(),
                        move |data: &mut [u16], _| {
                            if scratch.len() < data.len() {
                                scratch.resize(data.len(), 0.0);
                            }
                            mix_into_f32(&mut scratch[..data.len()], channels, &clips_cb);
                            for (o, &s) in data.iter_mut().zip(scratch.iter()) {
                                *o = ((s.clamp(-1.0, 1.0) * 0.5 + 0.5) * u16::MAX as f32) as u16;
                            }
                        },
                        err_fn,
                        None,
                    )
                    .ok()
            }
            _ => None,
        };

        if let Some(ref s) = stream {
            let _ = s.play();
        }
        (stream, output_rate)
    }
}

fn mix_into_f32(out: &mut [f32], channels: usize, clips: &Arc<Mutex<Vec<ActiveClip>>>) {
    out.fill(0.0);
    let Ok(mut list) = clips.lock() else {
        return;
    };
    let frames = out.len() / channels.max(1);
    for clip in list.iter_mut() {
        let len = clip.samples.len();
        for f in 0..frames {
            if clip.pos >= len {
                break;
            }
            let s = clip.samples[clip.pos] * clip.gain;
            clip.pos += 1;
            let base = f * channels;
            for ch in 0..channels {
                out[base + ch] += s;
            }
        }
    }
    list.retain(|c| c.pos < c.samples.len());
    for s in out.iter_mut() {
        *s = s.clamp(-0.95, 0.95);
    }
}

/// Synthesize a Classic Mac `SWSynthRec` square-wave tone list.
/// Mac Sound Driver tick = 1/60 s; `freq_hz = 783360.0 / count`.
fn synth_sw_sfx(tones: &[(u16, u16, u16)], sample_rate: f64) -> Vec<f32> {
    let mut out = Vec::new();
    let mut phase = 0.0f64;
    for &(count, amp, dur_ticks) in tones {
        let n_samples = ((dur_ticks as f64 / 60.0) * sample_rate).round() as usize;
        let freq = if count > 0 {
            783360.0 / count as f64
        } else {
            0.0
        };
        let vol = (amp as f32 / 255.0).clamp(0.0, 1.0);
        for _ in 0..n_samples {
            let s = if freq > 20.0 && freq < sample_rate * 0.45 {
                phase = (phase + freq / sample_rate) % 1.0;
                if phase < 0.5 { vol } else { -vol }
            } else {
                0.0
            };
            out.push(s);
        }
    }
    // Gentle 2ms fade-out to avoid click
    let fade = ((0.002 * sample_rate) as usize).min(out.len());
    let len = out.len();
    for i in 0..fade {
        out[len - 1 - i] *= i as f32 / fade.max(1) as f32;
    }
    out
}

/// Synthesize a Classic Mac `FTSoundRec` 4-voice song using the extracted 256-byte triangle wavetable.
fn synth_four_voice(chords: &[(u16, [u32; 4])], sample_rate: f64) -> Vec<f32> {
    const MAC_FT_RATE: f64 = 22254.545 / 256.0;
    let mut out = Vec::new();
    let mut phases = [0.0f64; 4];

    for &(dur_ticks, freqs) in chords {
        let n_samples = ((dur_ticks as f64 / 60.0) * sample_rate).round() as usize;
        let hz: [f64; 4] = freqs.map(|f| (f as f64 / 65536.0) * MAC_FT_RATE);
        for i in 0..n_samples {
            let mut sum = 0.0f32;
            let mut active = 0;
            for v in 0..4 {
                if hz[v] > 20.0 && hz[v] < sample_rate * 0.45 {
                    phases[v] = (phases[v] + hz[v] / sample_rate) % 1.0;
                    let idx = ((phases[v] * 256.0) as usize) & 255;
                    let sample = (WAVE_TABLE[idx] as f32 / 127.5) - 1.0;
                    sum += sample;
                    active += 1;
                }
            }
            // Slight envelope at chord edges for musical crispness
            let env = if i < 64 {
                i as f32 / 64.0
            } else if n_samples > 128 && i > n_samples - 96 {
                (n_samples - i) as f32 / 96.0
            } else {
                1.0
            };
            let s = if active > 0 { (sum * 0.25) * env } else { 0.0 };
            out.push(s);
        }
    }
    out
}
