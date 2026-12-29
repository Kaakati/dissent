//! Real voice I/O. While this device is in a call, a plain OS thread opens the microphone and
//! speaker, runs the microphone chain, sends 20 ms frames to the engine and plays back what the
//! engine mixes. Device callbacks and the frame loop never run on the async runtime.
//!
//! Mic levels go out on a watch channel ([`Voice::levels`]), about 20 times a second while a call or the mic test runs.
//! The push-to-talk key's presses come in through [`Voice::on_push_to_talk`]; the UI owns the OS shortcut.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use dissent_audio::{
    apply_gain, default_input_name, default_output_name, list_inputs, list_outputs, CaptureChain,
    CaptureStream, ChainSettings, DeviceInfo, DeviceKind, FrameReport, PlayoutStream,
};
use dissent_core::Engine;
use serde::{Deserialize, Serialize};
use tokio::sync::watch;
use tracing::{info, warn};

use crate::error::{AppError, Result};
use crate::mic_test::MicTest;
use crate::voice_settings::{chain_settings, output_gain, VoiceSettings};

/// 20 ms of mono audio at 48 kHz, the frame size the engine takes.
pub const FRAME: usize = 960;
const TICK: Duration = Duration::from_millis(20);
/// A tick that wakes this late is counted as a late tick in the counter summary.
const LATE_TICK: Duration = Duration::from_millis(5);
const RETRY: Duration = Duration::from_secs(2);
const FILE: &str = "audio.json";
const REPORT_EVERY: u64 = 500;
/// The engine's own default for when a forwarded call grows into a cascade.
pub const DEFAULT_CASCADE_AT: usize = 50;
const CASCADE_MIN: usize = 3;
const CASCADE_MAX: usize = 500;
/// Mic levels reach the UI at most this often, about 20 Hz.
const LEVEL_EVERY: Duration = Duration::from_millis(50);

/// The devices the user picked and the voice settings. `None` devices mean the system default.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioPrefs {
    pub input: Option<String>,
    pub output: Option<String>,
    /// Participant count at which a forwarded call grows into a cascade. `None` means the engine default.
    pub cascade_at: Option<usize>,
    pub voice: VoiceSettings,
}

/// What the voice thread should do. Decided from the call state, never from the microphone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plan {
    /// No call: no devices are open.
    Idle,
    /// In a call: the speaker plays and the microphone stays open. `capture` says whether mic frames are sent.
    Run { capture: bool },
}

/// The call state decides the plan. Frames are sent only in a joined, unmuted call.
pub fn plan(in_call: bool, muted: bool) -> Plan {
    if in_call {
        Plan::Run { capture: !muted }
    } else {
        Plan::Idle
    }
}

/// Splits whole 20 ms frames off the front of `pending`. The remainder stays for the next tick.
pub fn take_frames(pending: &mut Vec<f32>) -> Vec<Vec<f32>> {
    let whole = pending.len() / FRAME * FRAME;
    let rest = pending.split_off(whole);
    let frames = pending.as_chunks::<FRAME>().0.iter().map(|f| f.to_vec()).collect();
    *pending = rest;
    frames
}

/// The app's voice state: where prefs live, the saved device and voice choices, the running voice
/// thread, the running mic test and the push-to-talk state.
pub struct Voice {
    pub(crate) data_dir: PathBuf,
    pub(crate) prefs: Arc<Mutex<AudioPrefs>>,
    worker: Mutex<Option<Worker>>,
    pub(crate) test: Mutex<Option<MicTest>>,
    /// True while the push-to-talk key is held down.
    pub(crate) ptt_held: Arc<AtomicBool>,
    /// The latest mic level, while a call or the mic test runs.
    levels: watch::Sender<Option<MicLevel>>,
}

struct Worker {
    stop: Arc<AtomicBool>,
    capture_on: Arc<AtomicBool>,
    handle: JoinHandle<()>,
}

pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Voice {
    pub fn new(data_dir: PathBuf) -> Self {
        let prefs = load(&data_dir);
        Voice {
            data_dir,
            prefs: Arc::new(Mutex::new(prefs)),
            worker: Mutex::new(None),
            test: Mutex::new(None),
            ptt_held: Arc::new(AtomicBool::new(false)),
            levels: watch::channel(None).0,
        }
    }

    /// The mic level, about 20 times a second while a call or the mic test runs. Each receiver sees the latest only.
    pub fn levels(&self) -> watch::Receiver<Option<MicLevel>> {
        self.levels.subscribe()
    }

    pub(crate) fn level_reporter(&self) -> LevelReporter {
        LevelReporter::new(self.levels.clone())
    }

    /// The push-to-talk key went down (`true`) or up. Ignored unless push-to-talk is on, so a stale OS registration
    /// cannot open the mic.
    pub fn on_push_to_talk(&self, pressed: bool) {
        let on = lock(&self.prefs).voice.ptt_binding().is_some();
        self.ptt_held.store(on && pressed, Ordering::Relaxed);
    }

    /// The saved device and voice choices.
    pub fn prefs(&self) -> AudioPrefs {
        lock(&self.prefs).clone()
    }

    /// Starts the worker, or updates its mute state when it already runs.
    fn apply(&self, engine: Engine, plan: Plan) {
        let Plan::Run { capture } = plan else { return };
        let mut slot = lock(&self.worker);
        if let Some(worker) = slot.as_ref() {
            worker.capture_on.store(capture, Ordering::Relaxed);
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        let capture_on = Arc::new(AtomicBool::new(capture));
        let (s, c) = (stop.clone(), capture_on.clone());
        let (level, prefs, held) = (self.level_reporter(), self.prefs.clone(), self.ptt_held.clone());
        match thread::Builder::new()
            .name("dissent-voice".into())
            .spawn(move || run(level, engine, s, c, prefs, held))
        {
            Ok(handle) => *slot = Some(Worker { stop, capture_on, handle }),
            Err(e) => warn!(error = %e, "could not start the voice thread; this call is silent"),
        }
    }

    fn take(&self) -> Option<Worker> {
        lock(&self.worker).take()
    }

    /// True while a call's voice thread runs. The mic test yields to it, since a call owns the devices.
    pub fn in_call(&self) -> bool {
        lock(&self.worker).is_some()
    }

    /// Changes the saved preferences and writes them to disk. The memory copy changes only when
    /// the write succeeds.
    pub(crate) fn update_prefs(&self, change: impl FnOnce(&mut AudioPrefs)) -> Result<()> {
        let mut prefs = lock(&self.prefs).clone();
        change(&mut prefs);
        save(&self.data_dir, &prefs)?;
        *lock(&self.prefs) = prefs;
        Ok(())
    }

    /// Reads the call state of `engine` and starts, updates or stops the voice thread to match. Run on every call
    /// change; [`crate::Services`] does so from the engine's events.
    pub async fn sync(&self, engine: Option<Engine>) {
        let call_muted = engine.as_ref().and_then(|e| e.call_state().map(|c| c.muted));
        match (engine, call_muted) {
            (Some(engine), Some(muted)) => {
                // A call owns the devices, so a running mic test gives them up first.
                crate::mic_test::stop(self).await;
                self.apply(engine, plan(true, muted));
            }
            _ => self.stop().await,
        }
    }

    /// Stops the voice thread and waits until it has released both devices.
    pub async fn stop(&self) {
        let Some(worker) = self.take() else { return };
        worker.stop.store(true, Ordering::Relaxed);
        let _ = tokio::task::spawn_blocking(move || worker.handle.join()).await;
        info!("voice devices released");
    }

    /// The devices to choose from, the system defaults, and the saved choice. Lists the devices off the runtime.
    pub async fn audio_devices(&self) -> Result<AudioDevices> {
        let prefs = self.prefs();
        let (inputs, outputs, default_input, default_output) =
            tokio::task::spawn_blocking(|| (list_inputs(), list_outputs(), default_input_name(), default_output_name()))
                .await
                .map_err(AppError::msg)?;
        Ok(AudioDevices {
            inputs: entries(inputs.map_err(AppError::msg)?),
            outputs: entries(outputs.map_err(AppError::msg)?),
            default_input,
            default_output,
            input: prefs.input,
            output: prefs.output,
        })
    }

    /// Saves the chosen devices (`None` is the system default). A call in progress moves to them at once.
    pub async fn set_audio_devices(&self, engine: Option<Engine>, input: Option<String>, output: Option<String>) -> Result<()> {
        self.update_prefs(|prefs| {
            prefs.input = input;
            prefs.output = output;
        })?;
        self.stop().await;
        self.sync(engine).await;
        Ok(())
    }

    /// The cascade threshold the next calls use: the saved value, or the engine default.
    pub fn cascade_at(&self) -> usize {
        lock(&self.prefs).cascade_at.unwrap_or(DEFAULT_CASCADE_AT)
    }

    /// Saves the cascade threshold and applies it to the running engine. Calls take it as they migrate.
    pub fn set_cascade_at(&self, engine: Option<&Engine>, participants: usize) -> Result<()> {
        if !(CASCADE_MIN..=CASCADE_MAX).contains(&participants) {
            return Err(AppError::Message(format!("choose between {CASCADE_MIN} and {CASCADE_MAX} participants")));
        }
        self.update_prefs(|prefs| prefs.cascade_at = Some(participants))?;
        if let Some(engine) = engine {
            engine.set_cascade_at(participants);
        }
        Ok(())
    }
}

/// Makes new calls use the voice pipeline and the saved cascade setting. Call once for each engine.
/// The desktop chain does the noise suppression and AGC, so the engine's own copies are turned off.
pub fn prepare(engine: &Engine, voice: &Voice) {
    let prefs = lock(&voice.prefs).clone();
    engine.set_voice_audio(true);
    engine.set_voice_sender_config(dissent_audio::SenderConfig {
        noise_suppression: false,
        agc: false,
        ..dissent_audio::SenderConfig::default()
    });
    engine.set_cascade_at(prefs.cascade_at.unwrap_or(DEFAULT_CASCADE_AT));
}

/// How often the microphone thread drains its ring: short enough that a frame never waits long, long enough not to spin.
const MIC_PUMP: Duration = Duration::from_millis(5);

/// What the microphone thread tells the voice loop.
enum MicEvent {
    /// The device is open, and its frames follow.
    Opened,
    /// Converted 48 kHz mono samples, in capture order.
    Frames(Vec<f32>),
    /// The device would not open, or stopped.
    Failed(String),
}

/// A microphone that opens and is read on its own thread. The device stream is created, read and dropped on that
/// thread, so opening it (tens of milliseconds) never stalls playout, and a mute or a device change cannot either.
struct MicFeed {
    events: Receiver<MicEvent>,
    stop: Arc<AtomicBool>,
    overflows: Arc<AtomicU64>,
    /// True once the device is open, so its frames are the ones the echo canceller should hear.
    open: bool,
}

impl MicFeed {
    fn start(input: Option<String>) -> Self {
        let (tx, events) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let overflows = Arc::new(AtomicU64::new(0));
        let (s, o) = (stop.clone(), overflows.clone());
        let spawned = thread::Builder::new()
            .name("dissent-mic".into())
            .spawn(move || mic_thread(input.as_deref(), tx, s, o));
        if let Err(e) = spawned {
            // The closure, and with it the sender, is dropped here, so the first read reports the failure.
            warn!(error = %e, "could not start the microphone thread");
        }
        MicFeed { events, stop, overflows, open: false }
    }

    /// Moves the frames the thread has read into `pending` and notes the open. Returns the reason when the
    /// device failed.
    fn drain(&mut self, pending: &mut Vec<f32>) -> Option<String> {
        loop {
            match self.events.try_recv() {
                Ok(MicEvent::Opened) => {
                    self.open = true;
                    info!("microphone open");
                }
                Ok(MicEvent::Frames(frames)) => pending.extend_from_slice(&frames),
                Ok(MicEvent::Failed(e)) => return Some(e),
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => return Some("the microphone thread stopped".into()),
            }
        }
    }
}

impl Drop for MicFeed {
    /// Dropping the feed stops the thread, which then drops its stream.
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Opens the microphone, then reads it until told to stop or until the voice loop goes away. The stream never
/// leaves this thread.
fn mic_thread(input: Option<&str>, tx: Sender<MicEvent>, stop: Arc<AtomicBool>, overflows: Arc<AtomicU64>) {
    let mut mic = match CaptureStream::open(input) {
        Ok(mic) => mic,
        Err(e) => {
            let _ = tx.send(MicEvent::Failed(e.to_string()));
            return;
        }
    };
    if tx.send(MicEvent::Opened).is_err() {
        return;
    }
    let mut out = Vec::new();
    while !stop.load(Ordering::Relaxed) {
        mic.read_48k(&mut out);
        overflows.store(mic.overflows(), Ordering::Relaxed);
        if !out.is_empty() && tx.send(MicEvent::Frames(std::mem::take(&mut out))).is_err() {
            break;
        }
        thread::sleep(MIC_PUMP);
    }
}

fn due(retry_at: Option<Instant>) -> bool {
    match retry_at {
        None => true,
        Some(t) => Instant::now() >= t,
    }
}

/// One mic level, as the UI receives it from [`Voice::levels`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct MicLevel {
    /// The processed level before the gate, in dBFS. -100 is silence.
    pub db: f32,
    /// True when the frame passed the gate, so it is being sent.
    pub open: bool,
    /// The threshold the level is compared with, in dBFS.
    pub threshold_db: f32,
}

/// Sends mic levels to the UI at about 20 Hz. Each frame is reported only if the last report
/// is old enough.
pub struct LevelReporter {
    out: watch::Sender<Option<MicLevel>>,
    last: Option<Instant>,
}

impl LevelReporter {
    pub fn new(out: watch::Sender<Option<MicLevel>>) -> Self {
        LevelReporter { out, last: None }
    }

    pub fn report(&mut self, frame: FrameReport) {
        if self.last.is_some_and(|t| t.elapsed() < LEVEL_EVERY) {
            return;
        }
        self.last = Some(Instant::now());
        let level = MicLevel {
            db: frame.level_db,
            open: frame.open,
            threshold_db: frame.threshold_db,
        };
        // No receiver is fine: nobody is looking at the level now.
        self.out.send_replace(Some(level));
    }
}

impl Drop for LevelReporter {
    /// The level stops with the call or test that measured it.
    fn drop(&mut self) {
        self.out.send_replace(None);
    }
}

/// The voice thread. It owns the devices, so it opens and drops them on this thread.
fn run(
    mut level: LevelReporter,
    engine: Engine,
    stop: Arc<AtomicBool>,
    capture_on: Arc<AtomicBool>,
    prefs: Arc<Mutex<AudioPrefs>>,
    held: Arc<AtomicBool>,
) {
    let (input, output) = {
        let p = lock(&prefs);
        (p.input.clone(), p.output.clone())
    };
    // The microphone opens on its own thread and stays open for the whole call. Opening it blocks for tens of
    // milliseconds (measured 32 to 54 ms), and muting used to open and close it, which starved the playout.
    let mut mic = Some(MicFeed::start(input.clone()));
    let mut playout = match PlayoutStream::open(output.as_deref()) {
        Ok(p) => p,
        Err(e) => {
            warn!(error = %e, "no speaker; this call is silent");
            return;
        }
    };
    info!("speaker open");
    let mut chain = CaptureChain::new(ChainSettings::default());
    let mut retry_at: Option<Instant> = None;
    let mut pending: Vec<f32> = Vec::new();
    let mut play = vec![0f32; FRAME];
    let (mut sent, mut played) = (0u64, 0u64);
    // Counters for crackle. `late` and `worst_late` cover the last ten seconds. `seen` holds the running totals at the
    // last summary, in the order of the summary below, so each summary logs what changed since.
    let (mut late, mut worst_late) = (0u64, Duration::ZERO);
    let mut seen = (0u64, 0u64, 0u64, 0u64, 0u64, 0u64, 0u64);
    let mut next = Instant::now();

    while !stop.load(Ordering::Relaxed) {
        // Read the live settings each tick, so a change applies at once.
        let (settings, out_gain, ptt_on) = {
            let p = lock(&prefs);
            (chain_settings(&p.voice), output_gain(&p.voice), p.voice.ptt_binding().is_some())
        };
        chain.set_settings(settings);

        if mic.is_none() && due(retry_at) {
            mic = Some(MicFeed::start(input.clone()));
            retry_at = None;
        }
        if let Some(feed) = mic.as_mut() {
            if let Some(e) = feed.drain(&mut pending) {
                warn!(error = %e, "microphone unavailable; retrying");
                mic = None;
                pending.clear();
                retry_at = Some(Instant::now() + RETRY);
            }
        }
        engine.pull_playout(&mut play);
        apply_gain(&mut play, out_gain);
        // The speaker clips at full scale, so the reference is clipped the same way: it must match
        // what the speaker plays, or the canceller models a signal that never reached the air.
        for s in play.iter_mut() {
            *s = s.clamp(-1.0, 1.0);
        }
        // The echo canceller needs the audio as it leaves the speaker, pushed before the mic frames
        // that hear it. It is fed only while the mic runs, so its reference stays in step with them.
        if mic.as_ref().is_some_and(|m| m.open) {
            chain.push_far(&play);
        }
        // Frames reach `pending` only from an open device, and it is cleared when the device goes. Muted frames
        // still go through the chain, so its echo state stays in step, but nothing is sent.
        let sending = capture_on.load(Ordering::Relaxed);
        for mut frame in take_frames(&mut pending) {
            // With push-to-talk on, audio goes out only while the key is held.
            let allowed = sending && (!ptt_on || held.load(Ordering::Relaxed));
            let report = chain.process(&mut frame, allowed);
            level.report(report);
            if sending && engine.push_capture(&frame).is_ok() {
                sent += 1;
            }
        }
        playout.write_48k(&play);
        played += 1;
        if played % REPORT_EVERY == 0 {
            info!(sent, played, "voice frames");
            let underruns = playout.underruns();
            let overflows = mic.as_ref().map_or(0, |m| m.overflows.load(Ordering::Relaxed));
            let clipped = chain.clipped_samples();
            let echo = chain.echo_stats().unwrap_or_default();
            let (lost, concealed, silenced) = engine.playout_loss();
            let gate_flips = chain.gate_flips();
            info!(
                late_ticks = late,
                worst_late_ms = worst_late.as_secs_f64() * 1000.0,
                engine = ?chain.engine(),
                speaker_underruns = underruns.saturating_sub(seen.0),
                mic_overflows = overflows.saturating_sub(seen.1),
                clipped_samples = clipped.saturating_sub(seen.2),
                jitter_lost = lost.saturating_sub(seen.3),
                plc_frames = concealed.saturating_sub(seen.4),
                plc_silenced = silenced.saturating_sub(seen.5),
                gate_flips = gate_flips.saturating_sub(seen.6),
                echo_divergences_total = echo.divergence_events,
                echo_bypass_samples_total = echo.bypass_samples,
                suppressor_flips_total = echo.suppressor_flips,
                "audio counters: changes over the last ten seconds, totals marked _total"
            );
            seen = (underruns, overflows, clipped, lost, concealed, silenced, gate_flips);
            (late, worst_late) = (0, Duration::ZERO);
        }

        next += TICK;
        let now = Instant::now();
        if next > now {
            thread::sleep(next - now);
        } else {
            next = now;
        }
        let lag = Instant::now().saturating_duration_since(next);
        if lag > LATE_TICK {
            late += 1;
            worst_late = worst_late.max(lag);
        }
    }
    if let Err(e) = playout.stop() {
        warn!(error = %e, "speaker did not stop cleanly");
    }
}

fn load(data_dir: &Path) -> AudioPrefs {
    match fs::read_to_string(data_dir.join(FILE)) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
            warn!(error = %e, "ignoring invalid audio.json, using system defaults");
            AudioPrefs::default()
        }),
        Err(_) => AudioPrefs::default(),
    }
}

fn save(data_dir: &Path, prefs: &AudioPrefs) -> Result<()> {
    let text = serde_json::to_string_pretty(prefs).map_err(AppError::msg)?;
    let tmp = data_dir.join("audio.json.tmp");
    fs::write(&tmp, text)?;
    fs::rename(&tmp, data_dir.join(FILE))?;
    Ok(())
}

/// One device in a device list. `kind` is `headset`, `display` or `other`, for the icon.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DeviceEntry {
    pub name: String,
    pub is_default: bool,
    pub subtitle: Option<String>,
    pub kind: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AudioDevices {
    pub inputs: Vec<DeviceEntry>,
    pub outputs: Vec<DeviceEntry>,
    /// The system default microphone's name, or `None` when there is none.
    pub default_input: Option<String>,
    /// The system default speaker's name, or `None` when there is none.
    pub default_output: Option<String>,
    /// The microphone the user picked, or `None` for the default.
    pub input: Option<String>,
    /// The speaker the user picked, or `None` for the default.
    pub output: Option<String>,
}

fn kind_name(kind: DeviceKind) -> &'static str {
    match kind {
        DeviceKind::Headset => "headset",
        DeviceKind::Display => "display",
        DeviceKind::Other => "other",
    }
}

fn entries(list: Vec<DeviceInfo>) -> Vec<DeviceEntry> {
    list.into_iter()
        .map(|d| DeviceEntry {
            name: d.name,
            is_default: d.is_default,
            subtitle: d.subtitle,
            kind: kind_name(d.kind),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_call_means_no_devices() {
        assert_eq!(plan(false, false), Plan::Idle);
        assert_eq!(plan(false, true), Plan::Idle);
    }

    #[test]
    fn call_plays_and_captures_only_when_unmuted() {
        assert_eq!(plan(true, false), Plan::Run { capture: true });
        assert_eq!(plan(true, true), Plan::Run { capture: false });
    }

    #[test]
    fn frames_are_whole_and_the_rest_waits() {
        let mut pending = vec![0.5f32; FRAME * 2 + 100];
        let frames = take_frames(&mut pending);
        assert_eq!(frames.len(), 2);
        assert!(frames.iter().all(|f| f.len() == FRAME));
        assert_eq!(pending.len(), 100);
    }

    #[test]
    fn short_input_yields_no_frame() {
        let mut pending = vec![0.0f32; FRAME - 1];
        assert!(take_frames(&mut pending).is_empty());
        assert_eq!(pending.len(), FRAME - 1);
    }

    #[test]
    fn prefs_round_trip_and_missing_file_means_defaults() {
        let dir = std::env::temp_dir().join(format!("dissent-audio-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        assert_eq!(load(&dir), AudioPrefs::default());
        let prefs = AudioPrefs {
            input: Some("Mic".into()),
            output: None,
            cascade_at: Some(12),
            voice: VoiceSettings { input_volume: 150, ..VoiceSettings::default() },
        };
        save(&dir, &prefs).unwrap();
        assert_eq!(load(&dir), prefs);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn push_to_talk_presses_count_only_while_it_is_on() {
        let dir = std::env::temp_dir().join(format!("dissent-audio-ptt-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let voice = Voice::new(dir.clone());
        voice.on_push_to_talk(true);
        assert!(!voice.ptt_held.load(Ordering::Relaxed), "push-to-talk is off");
        voice.update_prefs(|p| p.voice = VoiceSettings { push_to_talk: true, ptt_key: Some("F8".into()), ..VoiceSettings::default() }).unwrap();
        voice.on_push_to_talk(true);
        assert!(voice.ptt_held.load(Ordering::Relaxed));
        voice.on_push_to_talk(false);
        assert!(!voice.ptt_held.load(Ordering::Relaxed));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_cascade_threshold_is_checked_and_saved() {
        let dir = std::env::temp_dir().join(format!("dissent-audio-cascade-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let voice = Voice::new(dir.clone());
        assert_eq!(voice.cascade_at(), DEFAULT_CASCADE_AT);
        assert!(voice.set_cascade_at(None, CASCADE_MIN - 1).is_err());
        voice.set_cascade_at(None, 12).unwrap();
        assert_eq!(Voice::new(dir.clone()).cascade_at(), 12);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn levels_are_published_at_most_twenty_times_a_second_and_cleared_at_the_end() {
        let dir = std::env::temp_dir().join(format!("dissent-audio-level-{}", std::process::id()));
        let voice = Voice::new(dir);
        let rx = voice.levels();
        let mut reporter = voice.level_reporter();
        let frame = |db| FrameReport { level_db: db, open: true, threshold_db: -50.0 };
        reporter.report(frame(-20.0));
        reporter.report(frame(-10.0));
        assert_eq!(rx.borrow().map(|l| l.db), Some(-20.0), "the second frame came too soon");
        drop(reporter);
        assert_eq!(*rx.borrow(), None);
    }

    #[test]
    fn device_kinds_have_stable_wire_names() {
        assert_eq!(kind_name(DeviceKind::Headset), "headset");
        assert_eq!(kind_name(DeviceKind::Display), "display");
        assert_eq!(kind_name(DeviceKind::Other), "other");
    }
}
