//! Settings tests. The plain ones need no engine: the section search, the shell setting edits, the key binder, the
//! sealed prefs file on a scratch profile. The engine-backed ones start a loopback engine and a scratch profile's
//! services (no engine of their own, a test vault, the sign-in hook a no-op, no audio devices) and drive the area as
//! the app would, clicking through its pages in the headless simulator. Run them only through
//! `scripts/fwtest.sh dissent-desktop-iced lib --ignored settings::`.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use dissent_app::shell_settings::ShellView;
use dissent_app::Services;
use dissent_core::Engine;
use dissent_ui_model::ui_prefs::{Look, UiPrefs};
use iced::futures::StreamExt;
use iced::Task;
use iced_runtime::Action;

use super::*;
use crate::areas::Cx;
use crate::store::Route;

const ROUTE: Route = Route::Home;

/// A scratch profile's services: a test vault, no credential store, no engine started.
fn scratch_services(tag: &str) -> (Arc<Services>, PathBuf) {
    let dir = std::env::temp_dir().join("dissent-iced-tests").join(format!("settings-{tag}-{}", rand::random::<u64>()));
    let config = dissent_app::StartupConfig {
        mode: dissent_app::Mode::Custom,
        data_dir: Some(dir.clone()),
        vault: Some(dissent_core::test_support::vault_for(&dir)),
        options: dissent_app::EngineOptions::for_tests(),
    };
    match Services::startup_with(config) {
        dissent_app::Startup::Ready(s) => (s, dir),
        other => panic!("expected a ready profile, got {other:?}"),
    }
}

#[test]
fn the_section_search_matches_labels_and_says_when_nothing_does() {
    assert_eq!(matching(""), Page::ALL.to_vec());
    assert_eq!(matching("  VOI "), vec![Page::Voice]);
    assert_eq!(matching("de"), vec![Page::Account, Page::Devices, Page::Inbox], "My identity, Devices, Offline delivery");
    assert!(matching("zzz").is_empty());
    assert_eq!(Page::Privacy.label(), "Contacts & privacy");
}

#[test]
fn a_shell_edit_changes_only_its_own_setting() {
    let view = ShellView {
        keep_running: true,
        start_at_login: false,
        start_at_login_available: true,
        start_at_login_note: None,
        notifications_muted: false,
        emoticons_as_text: false,
        keep_photo_metadata: false,
        dns_public_fallback: false,
    };
    let input = shell_input(&view, ShellEdit::ConvertEmoticons(false));
    assert_eq!(input.emoticons_as_text, Some(true));
    assert!(input.keep_running && !input.start_at_login && !input.notifications_muted);
    assert_eq!(input.keep_photo_metadata, None);
    assert!(shell_input(&view, ShellEdit::Notifications(false)).notifications_muted);
    assert_eq!(shell_input(&view, ShellEdit::StripPhotos(false)).keep_photo_metadata, Some(true));
    assert_eq!(shell_input(&view, ShellEdit::DnsFallback(true)).dns_public_fallback, Some(true));
    let after = shell_after(&view, ShellEdit::StartAtLogin(true));
    assert!(after.start_at_login && after.keep_running);
    assert!(shell_after(&view, ShellEdit::ConvertEmoticons(false)).emoticons_as_text);
}

#[test]
fn the_key_binder_turns_a_press_into_an_accelerator_and_escape_cancels() {
    use iced::keyboard::key::{Code, Named, Physical};
    use iced::keyboard::{Event, Key, Location, Modifiers};
    let press = |key: Key, code: Code, modifiers: Modifiers| {
        iced::Event::Keyboard(Event::KeyPressed {
            modified_key: key.clone(),
            key,
            physical_key: Physical::Code(code),
            location: Location::Standard,
            modifiers,
            text: None,
            repeat: false,
        })
    };
    let run = |e| voice::bind_key(e, iced::event::Status::Ignored, iced::window::Id::unique());
    match run(press(Key::Character("v".into()), Code::KeyV, Modifiers::CTRL)) {
        Some(Msg::Voice(voice::Msg::Bound(a))) => assert_eq!(a, "Control+KeyV"),
        other => panic!("expected a binding, got {other:?}"),
    }
    assert!(run(press(Key::Named(Named::Control), Code::ControlLeft, Modifiers::CTRL)).is_none(), "a modifier alone waits");
    assert!(matches!(run(press(Key::Named(Named::Escape), Code::Escape, Modifiers::empty())), Some(Msg::Voice(voice::Msg::BindCancel))));
}

#[test]
fn the_prefs_file_is_sealed_and_round_trips() {
    let (services, dir) = scratch_services("prefs");
    assert_eq!(prefs::load(&services), UiPrefs::default(), "no file yet");
    let p = UiPrefs { look: Look::Light, font_scale: 110, ..UiPrefs::default() };
    prefs::save(&services, &p).expect("save");
    let raw = std::fs::read(prefs::path(&services)).expect("written");
    assert!(raw.starts_with(b"DSF\x01"), "the engine's sealed-file magic");
    assert_ne!(&raw[4..], dissent_ui_model::ui_prefs::encode(&p).as_slice(), "never plaintext");
    assert_eq!(prefs::load(&services), p);
    std::fs::write(prefs::path(&services), b"DSF\x01garbage").expect("damage");
    assert_eq!(prefs::load(&services), UiPrefs::default(), "a damaged file reads as the defaults");
    drop(services);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_shipped_disclaimer_is_shown_from_about() {
    assert!(view::DISCLAIMER.contains(dissent_ui_model::disclaimer::TITLE));
    assert!(!dissent_ui_model::disclaimer::updated(view::DISCLAIMER).is_empty());
}

// ---- engine-backed ----

/// How often the start-at-login hook ran (it must never touch the real sign-in entry).
static LOGIN_CALLS: AtomicUsize = AtomicUsize::new(0);

fn counting_login(_: bool) -> dissent_app::Result<()> {
    LOGIN_CALLS.fetch_add(1, Ordering::SeqCst);
    Ok(())
}

struct Rig {
    engine: Engine,
    services: Arc<Services>,
    state: State,
    outs: Vec<Out>,
    dirs: Vec<PathBuf>,
}

impl Rig {
    async fn new(tag: &str) -> Self {
        let (engine, _rx, engine_dir) = crate::testing::engine(tag).await;
        let (services, dir) = scratch_services(tag);
        let hooks = Hooks { set_start_at_login: counting_login, audio: false };
        Self { engine, services, state: State::new(hooks), outs: Vec::new(), dirs: vec![engine_dir, dir] }
    }

    fn cx(&self) -> Cx<'_> {
        Cx { engine: &self.engine, services: Some(&self.services), route: &ROUTE }
    }

    /// Runs `task` and everything it leads to; outputs for the app are kept in `outs`.
    async fn settle(&mut self, task: Task<Msg>) {
        let mut queue = VecDeque::from([task]);
        while let Some(task) = queue.pop_front() {
            let Some(mut stream) = iced_runtime::task::into_stream(task) else { continue };
            while let Some(action) = stream.next().await {
                if let Action::Output(msg) = action {
                    if let Msg::Out(o) = &msg {
                        self.outs.push(o.clone());
                    }
                    let cx = Cx { engine: &self.engine, services: Some(&self.services), route: &ROUTE };
                    queue.push_back(self.state.update(msg, &cx));
                }
            }
        }
    }

    async fn act(&mut self, msg: Msg) {
        let cx = Cx { engine: &self.engine, services: Some(&self.services), route: &ROUTE };
        let task = self.state.update(msg, &cx);
        self.settle(task).await;
    }

    /// Clicks the widget showing `label` in the headless simulator and runs what the click does.
    async fn click(&mut self, label: &str) {
        let messages: Vec<Msg> = {
            let kit = crate::ui::Kit::default();
            let cx = self.cx();
            let mut ui = iced_test::Simulator::with_size(iced_test::core::Settings::default(), iced::Size::new(1280.0, 6000.0), self.state.view(&cx, &kit));
            ui.click(label).unwrap_or_else(|e| panic!("no {label:?} to click: {e:?}"));
            ui.into_messages().collect()
        };
        for m in messages {
            self.act(m).await;
        }
    }

    fn shows(&self, label: &str) -> bool {
        let kit = crate::ui::Kit::default();
        let cx = self.cx();
        let found = iced_test::Simulator::with_size(iced_test::core::Settings::default(), iced::Size::new(1280.0, 6000.0), self.state.view(&cx, &kit))
            .find(label)
            .is_ok();
        found
    }

    async fn finish(self) {
        let _ = self.engine.shutdown().await;
        drop(self.services);
        for d in self.dirs {
            let _ = std::fs::remove_dir_all(d);
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn every_page_opens_from_the_section_list_and_esc_closes_settings() {
    let mut rig = Rig::new("nav").await;
    rig.act(Msg::Open(None)).await;
    assert_eq!(rig.state.page(), Some(Page::Account));
    assert!(rig.shows("Change avatar"), "My identity opens first");
    let expect = [
        (Page::Recovery, "Sign and save"),
        (Page::Devices, "Link a new device"),
        (Page::Privacy, "Let people add me by address"),
        (Page::Inbox, "Find devices that offer"),
        (Page::Appearance, "Convert emoticons to emoji"),
        (Page::Notifications, "Play sounds"),
        (Page::Voice, "Push to Talk"),
        (Page::Keybinds, "Open the quick switcher"),
        (Page::Downloads, "Change"),
        (Page::Network, "Save network settings"),
        (Page::Updates, "Check for updates"),
        (Page::About, dissent_ui_model::disclaimer::TITLE),
    ];
    for (page, text) in expect {
        rig.click(page.label()).await;
        assert_eq!(rig.state.page(), Some(page), "{page:?} opens");
        assert!(rig.shows(text), "{page:?} shows {text:?}");
    }
    rig.act(Msg::Search("netw".into())).await;
    assert!(rig.shows("Network") && !rig.shows("Voice"));
    rig.act(Msg::Search("nothing like it".into())).await;
    assert!(rig.shows("No matching settings"));

    // Esc closes the top thing first: the disclaimer, then Settings.
    rig.click(Page::About.label()).await;
    rig.click(dissent_ui_model::disclaimer::TITLE).await;
    assert!(rig.state.disclaimer_open());
    rig.act(Msg::Escape).await;
    assert!(!rig.state.disclaimer_open() && rig.state.is_open(), "Esc closes the viewer and keeps Settings");
    rig.act(Msg::Escape).await;
    assert!(!rig.state.is_open());
    assert!(matches!(rig.outs.last(), Some(Out::Closed)));
    rig.act(Msg::Open(None)).await;
    assert_eq!(rig.state.page(), Some(Page::About), "it opens again where it was");
    rig.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn appearance_and_sounds_save_to_the_sealed_prefs_and_reach_the_app() {
    let mut rig = Rig::new("prefs").await;
    rig.act(Msg::Boot).await;
    assert!(matches!(rig.outs.last(), Some(Out::PrefsChanged(p)) if *p == UiPrefs::default()));
    rig.act(Msg::Open(Some(Page::Appearance))).await;
    rig.click("Light").await;
    rig.click("Compact").await;
    rig.click("110%").await;
    let p = *rig.state.prefs();
    assert_eq!((p.look, p.density, p.font_scale), (Look::Light, dissent_ui_model::ui_prefs::Density::Compact, 110));
    assert!(matches!(rig.outs.last(), Some(Out::PrefsChanged(q)) if *q == p));
    assert_eq!(prefs::load(&rig.services), p, "saved sealed in the profile");

    rig.click(Page::Notifications.label()).await;
    rig.click("Play sounds").await;
    assert!(!rig.state.prefs().sounds.enabled);
    rig.click("Sender and message").await;
    assert_eq!(prefs::load(&rig.services).sounds.content, dissent_ui_model::ui_prefs::NotifyContent::Both);
    rig.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn shell_settings_save_through_the_hook_and_roll_back_never_touching_the_sign_in_entry() {
    let mut rig = Rig::new("shell").await;
    rig.act(Msg::Open(Some(Page::Appearance))).await;
    rig.click("Convert emoticons to emoji").await;
    assert!(rig.state.shell().unwrap().emoticons_as_text);
    assert!(rig.services.shell().view().emoticons_as_text, "saved in shell.json");
    assert!(matches!(rig.outs.last(), Some(Out::ShellChanged(v)) if v.emoticons_as_text));
    let before = LOGIN_CALLS.load(Ordering::SeqCst);
    if rig.state.shell().unwrap().start_at_login_available {
        rig.click("Open Dissent when you sign in").await;
        assert!(rig.state.shell().unwrap().start_at_login);
        assert!(LOGIN_CALLS.load(Ordering::SeqCst) > before, "the app's hook, not the OS, registered it");
    }
    rig.click(Page::Privacy.label()).await;
    rig.click("Remove identifying details from photos and videos by default").await;
    assert!(rig.state.shell().unwrap().keep_photo_metadata, "off now: photos keep their details");
    rig.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn privacy_downloads_and_recovery_edit_the_engine() {
    let mut rig = Rig::new("engine").await;
    rig.act(Msg::Open(Some(Page::Privacy))).await;
    let was = rig.engine.address_discovery();
    rig.click("Let people add me by address").await;
    assert_eq!(rig.engine.address_discovery(), !was);
    rig.click("No one").await;
    assert_eq!(rig.engine.call_policy(), dissent_core::CallPolicy::NoOne);

    rig.click(Page::Downloads.label()).await;
    rig.act(Msg::Downloads(pages::DownloadsMsg::Text(true, "20".into()))).await;
    assert!(rig.state.downloads.upload.changed(rig.state.downloads.saved(true)));
    rig.act(Msg::Downloads(pages::DownloadsMsg::SaveLimit(true))).await;
    assert_eq!(rig.engine.size_limits().max_upload, 20 * dissent_ui_model::format::GB);
    rig.act(Msg::Downloads(pages::DownloadsMsg::Text(false, "0".into()))).await;
    assert!(rig.state.downloads.download.parsed().is_err(), "below the smallest limit");

    rig.click(Page::Recovery.label()).await;
    rig.click("Add guardian").await;
    assert!(rig.shows("Every contact is already a guardian."));
    assert!(rig.state.recovery.guardians.is_empty() && !rig.state.recovery.savable());
    rig.click("Cancel").await;
    assert!(!rig.state.is_open(), "Cancel drops the edits and closes Settings");
    rig.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn voice_saves_after_a_pause_and_a_new_key_goes_to_the_app_first() {
    let mut rig = Rig::new("voice").await;
    rig.act(Msg::Open(Some(Page::Voice))).await;
    assert!(!rig.state.voice.running, "no microphone in tests");
    rig.click("Push to Talk").await;
    let saved = dissent_app::voice_settings::voice_settings(rig.services.voice());
    assert!(saved.push_to_talk, "saved once the pause passed");
    rig.click("Set a key").await;
    assert!(rig.state.voice.binding);
    rig.act(Msg::Escape).await;
    assert!(!rig.state.voice.binding && rig.state.is_open(), "Esc stops the binder first");
    rig.act(Msg::Voice(voice::Msg::Bound("Control+KeyV".into()))).await;
    match rig.outs.last() {
        Some(Out::PushToTalk(s)) => assert_eq!(s.ptt_key.as_deref(), Some("Control+KeyV")),
        other => panic!("the key goes to the app to register: {other:?}"),
    }
    rig.act(Msg::VoiceSaved(Err("taken".into()))).await;
    assert_eq!(rig.state.voice.settings.as_ref().and_then(|s| s.ptt_key.clone()), None, "a failed save puts the saved key back");
    assert!(matches!(rig.outs.last(), Some(Out::Error(_))));
    rig.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn account_name_phrase_question_and_updates_check_go_out() {
    let mut rig = Rig::new("account").await;
    rig.act(Msg::Open(Some(Page::Account))).await;
    rig.act(Msg::Account(account::Msg::Name("  Ada  ".into()))).await;
    rig.act(Msg::Account(account::Msg::SaveName)).await;
    assert_eq!(rig.engine.me().display_name, "Ada");
    assert!(rig.outs.iter().any(|o| matches!(o, Out::Toast(t) if t == "Display name saved")));
    rig.click("Show recovery phrase").await;
    assert!(matches!(rig.state.confirm().map(|c| &c.action), Some(Ask::ShowPhrase)), "asks before showing");
    rig.act(Msg::Escape).await;
    assert!(rig.state.confirm().is_none() && rig.state.account.phrase.is_none());
    rig.act(Msg::Confirmed(Ask::ShowPhrase)).await;
    assert_eq!(rig.state.account.phrase.as_deref().map(|p| p.split_whitespace().count()), Some(24));

    rig.click(Page::Updates.label()).await;
    rig.click("Check for updates").await;
    assert!(matches!(rig.outs.last(), Some(Out::CheckForUpdates)));
    rig.act(Msg::UpdateChecked(Ok(None))).await;
    assert!(rig.shows("You’re up to date."));
    rig.finish().await;
}

/// Screenshots of every Settings page, for comparing with the shipped design by eye (`target/ui-shots/settings-*`):
/// `scripts/fwtest.sh dissent-desktop-iced lib --ignored settings::tests::shots::`.
mod shots {
    use crate::app::Message;
    use crate::testing::{engine, pump, send, snapshot_png};

    use super::*;

    fn out(name: &str) -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/ui-shots");
        std::fs::create_dir_all(&dir).unwrap();
        // `matches_image` writes `<name>-<renderer>.png` only when that file is missing; drop the last run's.
        for renderer in ["wgpu", "tiny-skia"] {
            let _ = std::fs::remove_file(dir.join(format!("{name}-{renderer}.png")));
        }
        dir.join(format!("{name}.png"))
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore = "networked: run with scripts/fwtest.sh"]
    async fn every_page() {
        let (engine, mut rx, _dir) = engine("shot-settings").await;
        engine.complete_first_run().expect("first run done");
        // A scratch profile's services, so the pages kept by the desktop app (voice, network, window) show as they do there.
        let (services, _sdir) = scratch_services("shots");
        let mut app = crate::testing::test_app();
        send(&mut app, Message::Booted(Ok(crate::boot::Booted { engine: engine.clone(), generation: 1, services: Some(services) }))).await;
        let only = std::env::var("SHOT_PAGE").ok();
        for page in Page::ALL {
            let name = format!("{page:?}").to_lowercase();
            if only.as_deref().is_some_and(|o| o != name) {
                continue;
            }
            send(&mut app, Message::Settings(Msg::Open(Some(page)))).await;
            pump(&mut app, &mut rx).await;
            snapshot_png(&app, 1600.0, 900.0, &out(&format!("iced-settings-{name}")));
            snapshot_png(&app, 1600.0, 2000.0, &out(&format!("iced-settings-{name}-tall")));
        }
        engine.shutdown().await.expect("shutdown");
    }
}
