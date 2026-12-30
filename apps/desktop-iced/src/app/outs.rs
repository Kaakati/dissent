//! What each area asks the app to do: one `*_out` per area, as its `WIRING.md` tables say, plus the OS side's asks.

use iced::{window, Task};

use super::{App, Message, Phase};
use crate::areas::files::os::Open;
use crate::areas::onboarding::{first_run, gate};
use crate::areas::{alerts, calls, chat, dialogs, files, people, recovery, server, settings};
use crate::desktop::{Ask, OsMsg};
use crate::store::Route;
use crate::ui::toast::ToastKind;
use crate::ui::Mode;

/// Dialog toasts that confirm something; the rest are failures.
fn dialog_toast_kind(text: &str) -> ToastKind {
    if text == "Link copied" || text == "Contact request sent" || text.starts_with("Saved to") {
        ToastKind::Info
    } else {
        ToastKind::Error
    }
}

impl App {
    pub(super) fn chat_out(&mut self, out: chat::Out) -> Task<Message> {
        match out {
            chat::Out::CountsChanged => self.store.counts_changed().map(Message::Store),
            chat::Out::Toast(text) => self.toast(ToastKind::Info, text),
            chat::Out::Jump { target, message } => self.jump(dissent_ui_model::links::MessageLink { place: target.place(), message_id: message }),
            // Already safe_href-checked (and, for masked links, wrong-site-confirmed): the external-link confirm.
            chat::Out::OpenLink(href) => self.update(Message::Dialogs(dialogs::Msg::OpenLink { label: href.clone(), href })),
            chat::Out::OpenFile(path) => self.update(Message::Files(files::Msg::OpenChecked(Open::Path(path)))),
            chat::Out::RevealFile(path) => self.update(Message::Files(files::Msg::OpenChecked(Open::Reveal(path)))),
            chat::Out::JoinInvite(link) => self.update(Message::Dialogs(dialogs::Msg::DeepLink(link))),
            chat::Out::ToggleMembers => {
                self.members_open = !self.members_open;
                self.sync_dm_panel()
            }
            // The header shows the button only while a found update is held, so this installs that one.
            chat::Out::ViewUpdate => match self.settings.updates.found.clone() {
                Some(info) => self.settings_out(settings::Out::ViewUpdate(info)),
                None => Task::none(),
            },
            chat::Out::StartCall { video } => match (video, calls::Place::of_route(&self.store.route)) {
                (true, Some(calls::Place::Dm { peer })) => self.update(Message::Calls(calls::Msg::StartVideoCall(peer))),
                (_, Some(place)) => self.update(Message::Calls(calls::Msg::StartCall(place))),
                _ => Task::none(),
            },
            chat::Out::NewGroupWith(peer, name) => self.update(Message::People(people::Msg::Act(people::Act::NewGroupWith(vec![(peer, name)])))),
            chat::Out::Profile(user) => {
                let community = self.store.open_community().map(str::to_owned);
                self.update(Message::People(people::Msg::ShowProfile { user, community }))
            }
        }
    }

    /// Points the people area's DM profile panel at the open conversation's person while the panel is on, and reads
    /// their profile when it changes.
    pub(super) fn sync_dm_panel(&mut self) -> Task<Message> {
        let peer = match &self.store.route {
            Route::Dm { peer } if self.members_open => Some(peer.clone()),
            _ => None,
        };
        if self.people.panel == peer {
            return Task::none();
        }
        self.people.panel = peer;
        self.people.panel_list = None;
        with_cx!(self, cx => self.people.flush(&cx).map(Message::People))
    }

    pub(super) fn people_out(&mut self, out: people::Out) -> Task<Message> {
        match out {
            people::Out::Open(route) => self.navigate(route),
            people::Out::Toast(text) => self.toast(ToastKind::Info, text),
            people::Out::ConversationsChanged => self.store.refresh_conversations().map(Message::Store),
            people::Out::CommunityChanged(id) => self.store.refresh_community(&id).map(Message::Store),
        }
    }

    pub(super) fn alerts_out(&mut self, out: alerts::Out) -> Task<Message> {
        match out {
            alerts::Out::Notify(toast) => {
                if self.os {
                    self.desktop.notifier.show(toast);
                }
                Task::none()
            }
            alerts::Out::Badge(count) if self.os => crate::os::badge::set(self.main_window, count),
            alerts::Out::Badge(_) => Task::none(),
            alerts::Out::ClearNotifications => {
                if self.os {
                    self.desktop.notifier.clear_delivered();
                }
                Task::none()
            }
            alerts::Out::Toast(text) => self.toast(ToastKind::Info, text),
            // The shell reads mutes and collapsed categories from the area when it draws.
            alerts::Out::PrefsChanged => Task::none(),
        }
    }

    pub(super) fn server_out(&mut self, out: server::Out) -> Task<Message> {
        match out {
            server::Out::Toast(kind, text) => self.toast(kind, text),
            server::Out::OpenServer(community) => {
                let list = self.store.refresh_communities().map(Message::Store);
                Task::batch([list, self.navigate(Route::Server { community, channel: None })])
            }
            server::Out::OpenChannel { community, channel } => self.navigate(Route::Server { community, channel: Some(channel) }),
            server::Out::Left(community) => self.left_server(community),
        }
    }

    pub(super) fn settings_out(&mut self, out: settings::Out) -> Task<Message> {
        match out {
            settings::Out::Closed => Task::none(),
            settings::Out::Toast(text) => self.toast(ToastKind::Info, text),
            settings::Out::Error(text) => self.toast(ToastKind::Error, text),
            settings::Out::ShellChanged(view) => {
                self.desktop.sync_mute(view.notifications_muted);
                self.update(Message::Chat(chat::Msg::SetConvertEmoticons(!view.emoticons_as_text)))
            }
            settings::Out::PrefsChanged(prefs) => {
                self.kit.set_mode(if prefs.look == dissent_ui_model::ui_prefs::Look::Light { Mode::Light } else { Mode::Dark });
                // `prefs.hardware_video` has no receiver: the video hub decodes in software only (OpenH264, rav1d),
                // so there is no GPU decoder to turn on. Settings says so under the switch.
                let chat = self.update(Message::Chat(chat::Msg::SetDensity(prefs.density)));
                Task::batch([chat, self.update(Message::Alerts(alerts::Msg::SetSounds(prefs.sounds)))])
            }
            settings::Out::PushToTalk(voice) => self.save_push_to_talk(voice),
            settings::Out::Restarted(engine) => self.restarted(engine),
            settings::Out::MeChanged => self.store.refresh_me().map(Message::Store),
            settings::Out::CheckForUpdates => match self.services() {
                Some(s) => Task::perform(async move { dissent_app::updates::check(&s).await.map_err(|e| e.to_string()) }, Message::UpdateChecked),
                None => Task::done(Message::UpdateChecked(Err("Update checks need a profile.".into()))),
            },
            settings::Out::ViewUpdate(info) => match crate::areas::updates::can_install() {
                // Downloaded and checked against the release key off the UI thread; the app restarts into it.
                Ok(_) if !self.updates.busy() => {
                    let note = self.toast(ToastKind::Info, format!("Downloading Dissent {}…", info.version));
                    Task::batch([note, self.update(Message::Updates(crate::areas::updates::Msg::Install))])
                }
                Ok(_) => self.toast(ToastKind::Info, self.updates.status().unwrap_or_else(|| "The update is already on its way.".into())),
                // Portable copies and source builds update by hand from the releases page.
                Err(why) => {
                    let note = self.toast(ToastKind::Info, why);
                    let href = dissent_app::updates::RELEASES_PAGE.to_string();
                    Task::batch([note, self.update(Message::Dialogs(dialogs::Msg::OpenLink { label: href.clone(), href }))])
                }
            },
            settings::Out::OpenLink(href) => self.update(Message::Dialogs(dialogs::Msg::OpenLink { label: href.clone(), href })),
            settings::Out::RecoverAccount => self.update(Message::Recovery(recovery::Msg::OpenRecover { start: String::new() })),
            settings::Out::OpenRecoveryLink(link) => self.update(Message::Recovery(recovery::Msg::OpenLink(link))),
        }
    }

    /// A new push-to-talk key: registered with the OS first (a key another app holds fails here and nothing is
    /// saved), then saved off the UI thread.
    fn save_push_to_talk(&mut self, voice: dissent_app::voice_settings::VoiceSettings) -> Task<Message> {
        let Some(services) = self.services() else {
            return self.update(Message::Settings(settings::Msg::VoiceSaved(Err("Voice settings need a profile.".into()))));
        };
        if let Err(e) = self.desktop.bind_push_to_talk(voice.ptt_binding()) {
            return self.update(Message::Settings(settings::Msg::VoiceSaved(Err(e))));
        }
        let saving = voice.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || dissent_app::voice_settings::set_voice_settings(services.voice(), saving).map_err(|e| e.to_string()))
                    .await
                    .map_err(|e| e.to_string())
                    .and_then(|r| r)
            },
            move |r| Message::PushToTalkSaved(voice.clone(), r),
        )
    }

    pub(super) fn push_to_talk_saved(&mut self, saved: dissent_app::voice_settings::VoiceSettings, result: Result<dissent_app::voice_settings::PttChange, String>) -> Task<Message> {
        let answer = match result {
            Ok(change) => match self.desktop.bind_push_to_talk(change.new.as_deref()) {
                Ok(()) => Ok(saved),
                Err(e) => Err(e),
            },
            Err(e) => {
                // Not saved: the key registered for it goes back to the saved one.
                let old = self.services().and_then(|s| dissent_app::voice_settings::saved_ptt_binding(s.voice()));
                if let Err(re) = self.desktop.bind_push_to_talk(old.as_deref()) {
                    tracing::warn!(error = %re, "could not restore the push-to-talk key");
                }
                Err(e)
            }
        };
        self.update(Message::Settings(settings::Msg::VoiceSaved(answer)))
    }

    pub(super) fn files_out(&mut self, out: files::Out) -> Task<Message> {
        match out {
            files::Out::JumpTo(link) => self.jump(link),
            files::Out::Picked(paths) => self.update(Message::Chat(chat::Msg::Picked(paths))),
            files::Out::Toast(text) => self.toast(ToastKind::Error, text),
        }
    }

    pub(super) fn dialogs_out(&mut self, out: dialogs::Out) -> Task<Message> {
        match out {
            dialogs::Out::Toast(text) => {
                let kind = dialog_toast_kind(&text);
                self.toast(kind, text)
            }
            dialogs::Out::OpenServer(community) => {
                let list = self.store.refresh_communities().map(Message::Store);
                Task::batch([list, self.navigate(Route::Server { community, channel: None })])
            }
            dialogs::Out::OpenDm { peer, .. } => {
                let list = self.store.refresh_conversations().map(Message::Store);
                Task::batch([list, self.navigate(Route::Dm { peer })])
            }
            dialogs::Out::OpenMessage(link) => {
                if self.knows(&link.place) {
                    self.jump(link)
                } else {
                    self.toast(ToastKind::Error, dialogs::route::MESSAGE_MISSING)
                }
            }
            dialogs::Out::Recovery(link) => self.update(Message::Recovery(recovery::Msg::OpenLink(link))),
            dialogs::Out::OpenDevices(code) => self.update(Message::Settings(settings::Msg::DeviceLink(code))),
            // Carry on starting: the engine starts only once the notice is accepted.
            dialogs::Out::DisclaimerAccepted => match self.phase {
                Phase::Booting => self.start(),
                _ => Task::none(),
            },
            dialogs::Out::Quit => crate::desktop::quit(self.services().as_ref()).map(Message::Os),
        }
    }

    pub(super) fn gate_out(&mut self, out: gate::Out) -> Task<Message> {
        match out {
            gate::Out::Booted(booted) => self.update(Message::Booted(Ok(booted))),
            gate::Out::Restart => {
                // The saved choice applies to a fresh process: start one with the same arguments, then leave.
                match std::env::current_exe() {
                    Ok(exe) => {
                        if let Err(e) = std::process::Command::new(exe).args(std::env::args_os().skip(1)).spawn() {
                            tracing::error!(error = %e, "could not start Dissent again");
                        }
                    }
                    Err(e) => tracing::error!(error = %e, "could not find this program to start it again"),
                }
                iced::exit()
            }
            gate::Out::Quit => iced::exit(),
            gate::Out::Toast(text) => self.toast(ToastKind::Info, text),
        }
    }

    pub(super) fn first_run_out(&mut self, out: first_run::Out) -> Task<Message> {
        match out {
            first_run::Out::EngineRestarted(booted) => self.install(booted),
            first_run::Out::RecoverWithGuardians => self.update(Message::Recovery(recovery::Msg::OpenRecover { start: String::new() })),
            first_run::Out::Toast(text) => self.toast(ToastKind::Info, text),
        }
    }

    pub(super) fn calls_out(&mut self, out: calls::Out) -> Task<Message> {
        match out {
            calls::Out::Toast(text) => self.toast(ToastKind::Info, text),
            calls::Out::Navigate(route) => self.navigate(route),
            // The call header's search filters the conversation's messages, as the chat header's does.
            calls::Out::Search(q) => self.update(Message::Chat(chat::Msg::Filter(q))),
            calls::Out::OpenStreamWindow { .. } => {
                // The title comes from `App::title`, which asks the area for the window it owns.
                let (_, open) = window::open(calls::stream_window_settings());
                open.map(|id| Message::Calls(calls::Msg::StreamWindowOpened(id)))
            }
        }
    }

    pub(super) fn os_msg(&mut self, msg: OsMsg) -> Task<Message> {
        let services = self.services();
        let (task, asks) = self.desktop.update(msg, self.main_window, services.as_ref());
        let mut tasks = vec![task.map(Message::Os)];
        for ask in asks {
            tasks.push(match ask {
                Ask::Open(conv) => match Route::of_conv_key(&conv) {
                    Some(route) => self.navigate(route),
                    None => Task::none(),
                },
                Ask::Links(links) => {
                    let mut t = Vec::new();
                    for link in links {
                        if matches!(self.phase, Phase::Running(_)) {
                            t.push(self.update(Message::Dialogs(dialogs::Msg::DeepLink(link))));
                        } else {
                            self.queue_link(link);
                        }
                    }
                    Task::batch(t)
                }
                Ask::Visible(on) => self.update(Message::Calls(calls::Msg::MainVisible(on))),
                Ask::PushToTalk(held) => self.update(Message::Calls(calls::Msg::PushToTalk(held))),
            });
        }
        Task::batch(tasks)
    }

    pub(super) fn recovery_out(&mut self, out: recovery::Out) -> Task<Message> {
        match out {
            recovery::Out::Toast(text) => self.toast(ToastKind::Info, text),
            recovery::Out::Error(text) => self.toast(ToastKind::Error, text),
        }
    }
}
