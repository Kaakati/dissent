//! Settings › Voice (`settings/voice-page.tsx`, `voice/mic-monitor.ts`, `lib/voice.ts`): the devices, the volumes, the
//! mic test with its 40-bar meter, the input profile, the Custom profile's processing, the echo engine, the input
//! sensitivity, push to talk and its key, and hardware video decoding.
//!
//! While the page is open the microphone runs through the call chain (`mic_test::start(voice, false)`), so the meter
//! moves; Mic Test turns its playback on. Leaving the page stops it. The levels arrive through a subscription only
//! while the test runs. A change shows at once and is saved 150 ms after the last one; a failed save puts the saved
//! settings back. A new push-to-talk key goes to the app first ([`super::Out::PushToTalk`]), which registers it with
//! the OS before it is saved.
//!
//! In tests [`super::Hooks::audio`] is off: the page reads the saved settings but never lists or opens a device.

use std::hash::{Hash, Hasher};
use std::time::{Duration, Instant};

use dissent_app::voice::{AudioDevices, MicLevel};
use dissent_app::voice_settings::{self, EchoEngineChoice, NoiseMode, Profile, VoiceSettings, MAX_VOLUME};
use dissent_ui_model::settings::{accelerator, Held, SILENT_AFTER_MS, SILENT_DB};
use iced::{Subscription, Task};
use tokio::sync::watch;

use super::{blocking, err, fail, out, Out};
use crate::areas::Cx;

/// The save waits this long after the last change, as the web page's slider does.
pub const SAVE_AFTER: Duration = Duration::from_millis(150);

/// The input profiles, in the page's order: label and second line.
pub const PROFILES: [(Profile, &str, &str); 3] = [
    (Profile::VoiceIsolation, "Voice Isolation", "Strong noise suppression"),
    (Profile::Studio, "Studio", "No processing"),
    (Profile::Custom, "Custom", "Choose each setting"),
];

/// The system device's label: Windows calls it "Windows Default", as its own menus do.
pub fn system_label(fallback: Option<&str>) -> String {
    let base = if cfg!(windows) { "Windows Default" } else { "System default" };
    match fallback {
        Some(name) => format!("{base} ({name})"),
        None => base.to_string(),
    }
}

/// The mic levels as a subscription's data: one stream per page visit.
#[derive(Clone)]
pub struct Levels {
    visit: u64,
    rx: watch::Receiver<Option<MicLevel>>,
}

impl Hash for Levels {
    fn hash<H: Hasher>(&self, state: &mut H) {
        "settings-mic-levels".hash(state);
        self.visit.hash(state);
    }
}

fn level_stream(levels: &Levels) -> impl iced::futures::Stream<Item = super::Msg> + use<> {
    iced::futures::stream::unfold(levels.rx.clone(), |mut rx| async move {
        rx.changed().await.ok()?;
        let level = *rx.borrow_and_update();
        Some((m(Msg::Level(level)), rx))
    })
}

#[derive(Default)]
pub struct State {
    pub settings: Option<VoiceSettings>,
    saved: Option<VoiceSettings>,
    pub devices: Option<AudioDevices>,
    pub binding: bool,
    pub testing: bool,
    /// The microphone runs for the meter.
    pub running: bool,
    pub error: Option<String>,
    pub db: f32,
    pub live_threshold: Option<f32>,
    last_level: Option<Instant>,
    levels: Option<Levels>,
    visit: u64,
    pending: u64,
}

#[derive(Clone, Debug)]
pub enum Msg {
    Loaded(VoiceSettings),
    Devices(Result<AudioDevices, String>),
    Started(Result<(), String>),
    Device { input: bool, name: Option<String> },
    InputVolume(u32),
    OutputVolume(u32),
    Profile(Profile),
    Noise(NoiseMode),
    Echo(EchoEngineChoice),
    EchoCancellation(bool),
    Agc(bool),
    AutoSensitivity(bool),
    Threshold(f32),
    PushToTalk(bool),
    Bind,
    BindCancel,
    Bound(String),
    ToggleTest,
    Level(Option<MicLevel>),
    Tick,
    SaveNow(u64),
    Saved(Result<VoiceSettings, String>),
    Stopped,
}

fn m(msg: Msg) -> super::Msg {
    super::Msg::Voice(msg)
}

/// A key press while the binder waits: Escape cancels, a key with its modifiers becomes the accelerator.
pub fn bind_key(event: iced::Event, _status: iced::event::Status, _window: iced::window::Id) -> Option<super::Msg> {
    use iced::keyboard::key::{Named, Physical};
    use iced::keyboard::{Event, Key};
    let iced::Event::Keyboard(Event::KeyPressed { key, physical_key, modifiers, .. }) = event else { return None };
    if key == Key::Named(Named::Escape) {
        return Some(m(Msg::BindCancel));
    }
    let Physical::Code(code) = physical_key else { return None };
    let held = Held { ctrl: modifiers.control(), alt: modifiers.alt(), shift: modifiers.shift(), meta: modifiers.logo() };
    accelerator(&format!("{code:?}"), held).map(|a| m(Msg::Bound(a)))
}

impl State {
    /// Opens the page: reads the saved settings, and with real audio lists the devices and starts the microphone.
    pub fn open(&mut self, cx: &Cx, audio: bool) -> Task<super::Msg> {
        let Some(s) = cx.services.cloned() else { return Task::none() };
        self.visit += 1;
        let settings = voice_settings::voice_settings(s.voice());
        self.saved = Some(settings.clone());
        self.settings = Some(settings);
        if !audio {
            return Task::none();
        }
        self.levels = Some(Levels { visit: self.visit, rx: s.voice().levels() });
        let list = s.clone();
        Task::batch([
            Task::perform(async move { list.voice().audio_devices().await.map_err(err) }, |r| m(Msg::Devices(r))),
            Task::perform(async move { dissent_app::mic_test::start(s.voice(), false).await.map_err(err) }, |r| m(Msg::Started(r))),
        ])
    }

    /// Leaves the page: stops the microphone.
    pub fn leave(&mut self, cx: &Cx) -> Task<super::Msg> {
        self.binding = false;
        self.testing = false;
        self.levels = None;
        if !std::mem::take(&mut self.running) {
            return Task::none();
        }
        match cx.services.cloned() {
            Some(s) => Task::perform(async move { dissent_app::mic_test::stop(s.voice()).await }, |()| m(Msg::Stopped)),
            None => Task::none(),
        }
    }

    pub fn subscription(&self) -> Subscription<super::Msg> {
        match (&self.levels, self.running) {
            (Some(levels), true) => Subscription::batch([
                Subscription::run_with(levels.clone(), level_stream),
                iced::time::every(Duration::from_millis(SILENT_AFTER_MS)).map(|_| m(Msg::Tick)),
            ]),
            _ => Subscription::none(),
        }
    }

    /// Changes the shown settings and saves them after [`SAVE_AFTER`].
    fn change(&mut self, f: impl FnOnce(&mut VoiceSettings)) -> Task<super::Msg> {
        let Some(s) = self.settings.as_mut() else { return Task::none() };
        f(s);
        self.pending += 1;
        let at = self.pending;
        Task::perform(tokio::time::sleep(SAVE_AFTER), move |()| m(Msg::SaveNow(at)))
    }

    pub fn update(&mut self, msg: Msg, cx: &Cx) -> Task<super::Msg> {
        match msg {
            Msg::Loaded(s) => {
                self.saved = Some(s.clone());
                self.settings = Some(s);
                Task::none()
            }
            Msg::Devices(r) => match r {
                Ok(d) => {
                    self.devices = Some(d);
                    Task::none()
                }
                Err(e) => fail(e),
            },
            Msg::Started(r) => {
                match r {
                    Ok(()) => {
                        self.running = true;
                        self.error = None;
                    }
                    Err(e) => self.error = Some(e),
                }
                Task::none()
            }
            Msg::Device { input, name } => {
                let Some(s) = cx.services.cloned() else { return Task::none() };
                let (cur_in, cur_out) = self.devices.as_ref().map(|d| (d.input.clone(), d.output.clone())).unwrap_or_default();
                let (i, o) = if input { (name, cur_out) } else { (cur_in, name) };
                let engine = cx.engine.clone();
                let restart = self.running;
                Task::perform(
                    async move {
                        s.voice().set_audio_devices(Some(engine), i, o).await.map_err(err)?;
                        if restart {
                            // The meter follows the new microphone.
                            dissent_app::mic_test::stop(s.voice()).await;
                            dissent_app::mic_test::start(s.voice(), false).await.map_err(err)?;
                        }
                        s.voice().audio_devices().await.map_err(err)
                    },
                    |r| m(Msg::Devices(r)),
                )
            }
            Msg::InputVolume(v) => self.change(|s| s.input_volume = v.min(MAX_VOLUME)),
            Msg::OutputVolume(v) => self.change(|s| s.output_volume = v.min(MAX_VOLUME)),
            Msg::Profile(p) => self.change(|s| s.profile = p),
            Msg::Noise(n) => self.change(|s| s.noise_suppression = n),
            Msg::Echo(e) => self.change(|s| s.echo_engine = e),
            Msg::EchoCancellation(on) => self.change(|s| s.echo_cancellation = on),
            Msg::Agc(on) => self.change(|s| s.agc = on),
            Msg::AutoSensitivity(on) => self.change(|s| s.auto_sensitivity = on),
            Msg::Threshold(db) => self.change(|s| s.threshold_db = db.round()),
            Msg::PushToTalk(on) => self.change(|s| s.push_to_talk = on),
            Msg::Bind => {
                self.binding = true;
                Task::none()
            }
            Msg::BindCancel => {
                self.binding = false;
                Task::none()
            }
            Msg::Bound(accel) => {
                self.binding = false;
                if voice_settings::parse_key(&accel).is_err() {
                    return fail("That key can’t be used for push to talk.");
                }
                self.change(|s| s.ptt_key = Some(accel))
            }
            Msg::ToggleTest => {
                let Some(s) = cx.services.cloned() else { return Task::none() };
                if !self.running {
                    return Task::none();
                }
                self.testing = !self.testing;
                let playback = self.testing;
                Task::perform(async move { dissent_app::mic_test::start(s.voice(), playback).await.map_err(err) }, |r| m(Msg::Started(r)))
            }
            Msg::Level(level) => {
                if let Some(l) = level {
                    self.db = l.db;
                    self.live_threshold = Some(l.threshold_db);
                    self.last_level = Some(Instant::now());
                }
                Task::none()
            }
            Msg::Tick => {
                if self.last_level.is_none_or(|t| t.elapsed() >= Duration::from_millis(SILENT_AFTER_MS)) {
                    self.db = SILENT_DB;
                }
                Task::none()
            }
            Msg::SaveNow(at) => {
                if at != self.pending {
                    return Task::none();
                }
                let (Some(next), Some(s)) = (self.settings.clone(), cx.services.cloned()) else { return Task::none() };
                let saved_key = self.saved.as_ref().and_then(|s| s.ptt_binding().map(str::to_owned));
                if next.ptt_binding().map(str::to_owned) != saved_key {
                    // The OS registration comes first; the app saves and answers with `Msg::VoiceSaved`.
                    return out(Out::PushToTalk(next));
                }
                blocking(move || voice_settings::set_voice_settings(s.voice(), next.clone()).map(|_| next).map_err(err), |r| m(Msg::Saved(r)))
            }
            Msg::Saved(r) => match r {
                Ok(s) => {
                    self.saved = Some(s);
                    Task::none()
                }
                Err(e) => {
                    self.settings.clone_from(&self.saved);
                    fail(e)
                }
            },
            Msg::Stopped => Task::none(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_device_names_the_default() {
        let base = system_label(None);
        assert!(base == "Windows Default" || base == "System default");
        assert_eq!(system_label(Some("Mic")), format!("{base} (Mic)"));
    }
}
