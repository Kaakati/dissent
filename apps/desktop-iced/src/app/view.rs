//! The window content. The main window: the boot line, the onboarding gate, or the running app (the shell with the
//! open place's pane, or a full-window page), every area's dialogs over it, the dialogs area's stack over everything
//! and the toasts on top. A pop-out stream window shows the calls area's stream.

use iced::widget::{column, stack, Space};
use iced::{window, Element};

use super::{App, Message, Phase};
use crate::areas::{people, titlebar, Cx};
use crate::boot::Booted;
use crate::store::Route;
use crate::ui::{organisms, templates};
use crate::ui::templates::Pane;
use crate::views::{self, shell};

impl App {
    pub fn view(&self, window: window::Id) -> Element<'_, Message> {
        if window != self.main_window {
            if self.calls.owns_window(window) {
                return self.calls.stream_window(&self.kit, self.video.as_ref()).map(Message::Calls);
            }
            return Space::new().into();
        }
        let page: Element<'_, Message> = match &self.phase {
            Phase::Booting => views::centered("Starting Dissent…"),
            Phase::Gate(g) => g.view().map(Message::Gate),
            Phase::Running(b) => self.running(b),
        };
        let page = self.dialogs.over(page, Message::Dialogs);
        // The title bar stays above the dialogs, so the window can be moved and closed while one is open.
        let bar = self.titlebar.view(&self.kit, self.place()).map(Message::Titlebar);
        let window = column![bar, page];
        let window = titlebar::resize_edges(window.into(), self.titlebar.maximized(), Message::Titlebar);
        stack![window, self.toasts.view(&self.kit.icons, Message::Toast)].into()
    }

    /// What the title bar names: the full-window page (Settings), the files page, or the open place.
    fn place(&self) -> titlebar::Place<'_> {
        use crate::areas::files::Page;
        let community = || self.store.community();
        if self.settings.is_open() {
            return titlebar::Place::Settings;
        }
        match self.files.page() {
            Some(Page::Transfers) => return titlebar::Place::Transfers,
            Some(Page::Saved) => return titlebar::Place::Saved,
            Some(Page::Tracker { .. }) => return community().map_or(titlebar::Place::UnknownServer, |c| titlebar::Place::Files { server: c.name.as_str() }),
            None => {}
        }
        match &self.store.route {
            Route::Home => titlebar::Place::Friends,
            Route::Dm { .. } | Route::Group { .. } => titlebar::Place::Direct,
            Route::Server { .. } => match community() {
                Some(c) => titlebar::Place::Server { id: c.id.as_str(), name: c.name.as_str(), picture: self.shell.picture(c.icon.as_deref()) },
                None => titlebar::Place::UnknownServer,
            },
        }
    }

    fn look(&self) -> people::Look<'_> {
        people::Look {
            kit: &self.kit,
            images: &self.shell.images,
            conversations: self.store.conversations.value().map_or(&[][..], |l| &l[..]),
            communities: self.store.communities.value().map_or(&[][..], |l| &l[..]),
            community: self.store.community(),
            me: self.store.me.value().map(|m| m.root_id.as_str()),
        }
    }

    fn running<'a>(&'a self, b: &'a Booted) -> Element<'a, Message> {
        let cx = Cx { engine: &b.engine, services: b.services.as_ref(), route: &self.store.route };
        // The first-run screen covers the app until Continue; it hosts its own dialogs.
        if self.first_run.is_open() {
            return self.first_run.view(&cx).map(Message::FirstRun);
        }
        let look = self.look();
        let base: Element<'a, Message> = if self.settings.is_open() {
            self.settings.view(&cx, &self.kit).map(Message::Settings)
        } else if self.server.page_open() {
            self.server.view(&cx, &self.kit).map(Message::Server)
        } else {
            let main = self.calls.pane(&cx, &self.kit, self.video.as_ref(), self.voice_channel_name(), self.place_pane(&cx, look), Message::Calls);
            if self.calls.covers_window() {
                main.into_element()
            } else {
                let around = shell::Around { store: &self.store, alerts: &self.alerts, people: &self.people, transfers: self.files.active_count(), update: self.update_shown() };
                let bar = self.calls.mini_bar(&self.kit).map(|e| e.map(Message::Calls));
                self.shell.view_with_bar(around, &self.kit, main, self.right_panel(look), bar, Message::Shell)
            }
        };
        let mut layers: Vec<organisms::Layer<'a, Message>> = Vec::new();
        layers.extend(self.server.layers(&cx, &self.kit).into_iter().map(|l| shell::map_layer(l, Message::Server)));
        layers.extend(self.people.layers(look).into_iter().map(|l| shell::map_layer(l, Message::People)));
        layers.extend(self.chat.layers(&self.kit).into_iter().map(|l| shell::map_layer(l, Message::Chat)));
        layers.extend(self.updates.layers(&self.kit).into_iter().map(|l| shell::map_layer(l, Message::Updates)));
        layers.extend(self.recovery.layers(&self.kit).into_iter().map(|l| shell::map_layer(l, Message::Recovery)));
        // The ringing dialog comes last among them, so it is on top.
        layers.extend(self.calls.layers(&self.kit).into_iter().map(|l| shell::map_layer(l, Message::Calls)));
        // Always in the host, dialogs or none, so the app keeps its place in the widget tree and its widget state
        // (scroll positions, cursors) when a dialog opens or closes.
        templates::host(base, layers)
    }

    /// The open place's pane before the calls area wraps it: a files page, the Friends page at Home, or the chat.
    fn place_pane<'a>(&'a self, cx: &Cx<'a>, look: people::Look<'a>) -> Pane<'a, Message> {
        if self.files.page().is_some() {
            return Pane::whole(self.files.view(cx, &self.kit, Some(&self.shell.images)).map(Message::Files));
        }
        match &self.store.route {
            Route::Home => people::view(&self.people, look).map(Message::People),
            _ => {
                let members = matches!(self.store.route, Route::Server { .. } | Route::Group { .. } | Route::Dm { .. }).then_some(self.members_open);
                // In a DM or group call the stage has its own header, so the chat below it draws none (dm-call-split.tsx).
                let in_call = matches!(self.store.route, Route::Dm { .. } | Route::Group { .. })
                    && self.calls.board(&self.store.route, false) == Some(crate::areas::calls::Board::Call);
                let chrome = crate::areas::chat::Chrome { header: !in_call, members_open: members, images: Some(&self.shell.images),
                    // No call of this conversation on screen (its stage, lobby or join), so the header may start one.
                    calls: matches!(self.calls.board(&self.store.route, false), None | Some(crate::areas::calls::Board::Ended)) };
                // The header comes apart, so the shell spans it over the right column.
                let header = self.chat.view_header(&self.kit, chrome).map(|h| h.map(Message::Chat));
                let body = self.chat.view(cx, &self.kit, crate::areas::chat::Chrome { header: false, ..chrome }).map(Message::Chat);
                Pane { header, body }
            }
        }
    }

    /// The version the rail's update tile offers: a found update not put off with Later.
    pub(super) fn update_shown(&self) -> Option<&str> {
        self.settings.updates.found.as_ref().filter(|i| self.updates.button_shown(&i.version)).map(|i| i.version.as_str())
    }

    /// The route's channel name when it is a voice channel.
    fn voice_channel_name(&self) -> Option<&str> {
        let Route::Server { channel: Some(channel), .. } = &self.store.route else { return None };
        self.store.community().and_then(|v| v.channels.iter().find(|c| c.id == *channel && c.voice)).map(|c| c.name.as_str())
    }

    /// The member list beside a server, or a group's members beside the group.
    fn right_panel<'a>(&'a self, look: people::Look<'a>) -> Option<Element<'a, Message>> {
        if self.files.page().is_some() {
            return None;
        }
        // A call lobby or a voice channel's call board shows its roster and call details here instead of the members.
        if let Some(panel) = self.calls.right_panel(&self.store.route, &self.kit) {
            return Some(panel.map(Message::Calls));
        }
        match &self.store.route {
            // Friends' Active Now, which has no toggle.
            Route::Home => Some(people::friends_aside(&self.people, look).map(Message::People)),
            // The chat header's toggle closes the member list.
            Route::Server { .. } | Route::Group { .. } | Route::Dm { .. } if !self.members_open => None,
            Route::Server { community, .. } => {
                let view = self.store.community().filter(|v| v.id == *community)?;
                Some(people::members_view(&self.people, look, view).map(Message::People))
            }
            Route::Group { id } => {
                let conv = look.conversations.iter().find(|c| c.kind == "group" && c.id == *id)?;
                Some(people::group_members_view(&self.people, look, conv).map(Message::People))
            }
            // The person's profile panel (dm-panel.tsx), read from the people area.
            Route::Dm { peer } => Some(people::dm_panel_view(&self.people, look, peer).map(Message::People)),
        }
    }
}
