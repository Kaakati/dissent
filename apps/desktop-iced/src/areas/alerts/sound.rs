//! The web UI's sounds (`apps/desktop/ui-next/public/sounds/*.mp3`), played on the default output device through
//! `dissent-audio`'s `PlayoutStream`. The clips are stored here as 48 kHz mono signed 16-bit PCM, converted once with
//! `ffmpeg -i <name>.mp3 -ac 1 -ar 48000 -f s16le <name>.pcm`, so no MP3 decoder is needed. The ringtone loops
//! through [`ring`] until its [`Ring`] is dropped (the app drops it when the ringing dialog closes).
//!
//! Each play opens the output device on a blocking thread, writes the clip at playout pace and closes it. Tests never
//! play: `State::play_sounds` is set only when the app runs with a profile.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use iced::Task;

/// A sound the app plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sound {
    /// A new message (`notification.mp3`, base level 0.8).
    Message,
    /// Someone joined the voice channel or call (`voice-join.mp3`, 0.6).
    VoiceJoin,
    /// Someone left it (`voice-leave.mp3`, 0.6).
    VoiceLeave,
    /// An incoming call (`assets/audio/ringtone.mp3`, Dissent's own ringtone, converted with a 3 ms fade-in so the
    /// loop never clicks; 0.7), looped by [`ring`].
    Ringtone,
}

impl Sound {
    fn pcm(self) -> &'static [u8] {
        match self {
            Sound::Message => include_bytes!("sounds/notification.pcm"),
            Sound::VoiceJoin => include_bytes!("sounds/voice-join.pcm"),
            Sound::VoiceLeave => include_bytes!("sounds/voice-leave.pcm"),
            Sound::Ringtone => include_bytes!("sounds/ringtone.pcm"),
        }
    }

    /// The web UI's level for the clip, before the volume setting.
    pub fn level(self) -> f32 {
        match self {
            Sound::Message => 0.8,
            Sound::VoiceJoin | Sound::VoiceLeave => 0.6,
            Sound::Ringtone => 0.7,
        }
    }

    /// The clip as samples at `gain`.
    pub fn samples(self, gain: f32) -> Vec<f32> {
        self.pcm().as_chunks::<2>().0.iter().map(|b| f32::from(i16::from_le_bytes(*b)) / 32768.0 * gain).collect()
    }
}

/// The gain for `sound` at a volume setting of 0 to 100.
pub fn gain(sound: Sound, volume: u8) -> f32 {
    sound.level() * f32::from(volume.min(100)) / 100.0
}

/// Plays `sound` at `volume` (0 to 100). Finishes when the clip has played, or at once when there is no output.
pub fn play(sound: Sound, volume: u8) -> Task<()> {
    let g = gain(sound, volume);
    if g <= 0.0 {
        return Task::none();
    }
    Task::future(async move {
        let _ = tokio::task::spawn_blocking(move || {
            if let Err(e) = play_blocking(&sound.samples(g), &AtomicBool::new(false)) {
                tracing::debug!(error = %e, ?sound, "a sound did not play");
            }
        })
        .await;
    })
}

/// A ringtone that is playing. Dropping it stops the loop within about 10 ms.
#[derive(Debug)]
pub struct Ring(Arc<AtomicBool>);

impl Drop for Ring {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Loops the ringtone at `volume` until the returned [`Ring`] is dropped. The task finishes once the ring stops, or at
/// once when there is no output.
pub fn ring(volume: u8) -> (Task<()>, Ring) {
    let stop = Arc::new(AtomicBool::new(false));
    let ring = Ring(stop.clone());
    let g = gain(Sound::Ringtone, volume);
    if g <= 0.0 {
        return (Task::none(), ring);
    }
    let task = Task::future(async move {
        let _ = tokio::task::spawn_blocking(move || {
            let samples = Sound::Ringtone.samples(g);
            // One device stream for the whole ring, so the loop has no gap from reopening it.
            let looped = samples.iter().copied().cycle().take(samples.len() * RING_LOOPS).collect::<Vec<_>>();
            if let Err(e) = play_blocking(&looped, &stop) {
                tracing::debug!(error = %e, "the ringtone did not play");
            }
        })
        .await;
    });
    (task, ring)
}

/// How many times the clip repeats at most: a call rings for about a minute, and the clip is about 5 s.
const RING_LOOPS: usize = 12;

/// 10 ms at 48 kHz.
const CHUNK: usize = 480;

fn play_blocking(samples: &[f32], stop: &AtomicBool) -> Result<(), String> {
    use std::time::{Duration, Instant};
    let mut out = dissent_audio::PlayoutStream::open(None).map_err(|e| e.to_string())?;
    // Keep about 60 ms queued: the stream's ring holds one second, and its rate trim tracks a small cushion.
    let high = out.device_rate() as usize * 60 / 1000;
    for chunk in samples.chunks(CHUNK) {
        if stop.load(Ordering::Relaxed) {
            return out.stop().map_err(|e| e.to_string());
        }
        out.write_48k(chunk);
        let started = Instant::now();
        while out.buffered_frames() > high && started.elapsed() < Duration::from_millis(200) {
            std::thread::sleep(Duration::from_millis(3));
        }
    }
    // Let the tail drain before the stream closes.
    let started = Instant::now();
    while out.buffered_frames() > 0 && started.elapsed() < Duration::from_millis(300) {
        std::thread::sleep(Duration::from_millis(5));
    }
    out.stop().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clips_are_whole_and_scaled_by_the_volume() {
        for s in [Sound::Message, Sound::VoiceJoin, Sound::VoiceLeave, Sound::Ringtone] {
            let n = s.samples(1.0).len();
            assert!(n > 48_000 / 2, "{s:?} is at least half a second: {n}");
            assert!(s.samples(1.0).iter().all(|x| x.abs() <= 1.0));
        }
        assert!((gain(Sound::Message, 80) - 0.64).abs() < 1e-6);
        assert!((gain(Sound::VoiceJoin, 200) - 0.6).abs() < 1e-6, "the volume is clamped");
        assert_eq!(gain(Sound::Message, 0), 0.0);
    }

    #[test]
    fn dropping_a_ring_stops_it() {
        let (_, ring) = ring(0);
        let stop = ring.0.clone();
        assert!(!stop.load(Ordering::Relaxed));
        drop(ring);
        assert!(stop.load(Ordering::Relaxed));
    }
}
