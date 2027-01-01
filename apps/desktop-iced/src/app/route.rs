//! Navigation, and what the shell asks of the app: its own outs and the asks it hands to the owning areas
//! (`areas/people/WIRING.md`, "Shell").

use dissent_ui_model::links::{MessageLink, MessagePlace};
use iced::Task;

use super::{App, Message};
use crate::areas::calls::Place;
use crate::areas::chat::target::Target;
use crate::areas::server::{LayoutOp, Section};
use crate::areas::{alerts, calls, chat, files, people, server, settings, titlebar};
use crate::store::Route;
use crate::ui::organisms::toast::ToastKind;
use crate::views::shell::{Ask, Out};

/// The route a message link's place names.
pub fn route_of(place: &MessagePlace) -> Route {
    match place {
        MessagePlace::Channel { community, channel } => Route::Server { community: community.clone(), channel: Some(channel.clone()) },
        MessagePlace::Dm { peer } => Route::Dm { peer: peer.clone() },
        MessagePlace::Group { group } => Route::Group { id: group.clone() },
    }
}

/// The server settings section a shell page name opens ("Boosts" has none yet).
fn section_of(page: &str) -> Option<Section> {
    match page {
        "Server Profile" => Some(Section::Profile),
        "Privacy" => Some(Section::Privacy),
        "Members" => Some(Section::Members),
        "Invites" => Some(Section::Invites),
        "Bans" => Some(Section::Bans),
        _ => None,
    }
}

impl App {
    /// Goes to `route`: the store reads what it shows, chat opens its conversation, the files pages close, the calls
    /// area works out its boards again, and the badge follows.
    pub(super) fn navigate(&mut self, route: Route) -> Task<Message> {
        self.titlebar.visited(&self.store.route, &route);
        self.go(route)
    }

    /// [`App::navigate`] without adding to the title bar's history (Back and Forward walk it).
    fn go(&mut self, route: Route) -> Task<Message> {
        let target = match &route {
            Route::Server { community, channel: Some(channel) } => Some(Target::Channel { community: community.clone(), channel: channel.clone() }),
            Route::Dm { peer } => Some(Target::Dm { peer: peer.clone() }),
            Route::Group { id } => Some(Target::Group { id: id.clone() }),
            Route::Server { channel: None, .. } | Route::Home => None,
        };
        let store = self.store.navigate(route).map(Message::Store);
        Task::batch([
            store,
            self.update(Message::Chat(chat::Msg::Open(target))),
            self.update(Message::Files(files::Msg::Show(None))),
            self.update(Message::Calls(calls::Msg::Navigated)),
            self.sync_dm_panel(),
            self.badge(),
        ])
    }

    pub(super) fn titlebar_out(&mut self, out: titlebar::Out) -> Task<Message> {
        match out {
            titlebar::Out::Revisit(route) => self.go(route),
            titlebar::Out::Close => self.update(Message::Os(crate::desktop::OsMsg::CloseRequested(self.main_window))),
        }
    }

    /// Navigates to a message's place and shows the message there.
    pub(super) fn jump(&mut self, link: MessageLink) -> Task<Message> {
        let nav = self.navigate(route_of(&link.place));
        Task::batch([nav, self.update(Message::Chat(chat::Msg::JumpTo(link)))])
    }

    /// Whether this device knows the place a link names (a server it is in, a conversation it has).
    pub(super) fn knows(&self, place: &MessagePlace) -> bool {
        match place {
            MessagePlace::Channel { community, .. } => self.store.communities.value().is_some_and(|l| l.iter().any(|c| c.id == *community)),
            MessagePlace::Dm { peer } => self.store.conversations.value().is_some_and(|l| l.iter().any(|c| c.kind != "group" && c.peer == *peer)),
            MessagePlace::Group { group } => self.store.conversations.value().is_some_and(|l| l.iter().any(|c| c.kind == "group" && c.id == *group)),
        }
    }

    pub(super) fn shell_out(&mut self, out: Out) -> Task<Message> {
        match out {
            Out::Navigate(route) => self.navigate(route),
            Out::Toast(text) => self.toast(ToastKind::Info, text),
            Out::CountsChanged => self.store.counts_changed().map(Message::Store),
            Out::CommunitiesChanged => self.store.refresh_communities().map(Message::Store),
            Out::ConversationsChanged => self.store.refresh_conversations().map(Message::Store),
            Out::People(msg) => self.update(Message::People(msg)),
            Out::Alerts(msg) => self.update(Message::Alerts(msg)),
            Out::Ask(ask) => self.shell_ask(ask),
        }
    }

    fn shell_ask(&mut self, ask: Ask) -> Task<Message> {
        let server = |m: server::Msg| Message::Server(m);
        let msg = match ask {
            Ask::AddServer => server(server::Msg::CreateServer),
            // The tile shows only while a found update is held, so this installs that one.
            Ask::ViewUpdate => match self.settings.updates.found.clone() {
                Some(info) => Message::Updates(crate::areas::updates::Msg::OpenDialog(info)),
                None => return Task::none(),
            },
            Ask::JoinServer => server(server::Msg::JoinServer(None)),
            Ask::ServerSettings { community, page } => match page.and_then(section_of) {
                Some(section) => server(server::Msg::OpenSettingsAt(community, section)),
                None => server(server::Msg::OpenSettings(community)),
            },
            Ask::CreateChannel { community, voice, category } => server(server::Msg::CreateChannel { community, voice, category }),
            Ask::CreateCategory(community) => server(server::Msg::CreateCategory(community)),
            Ask::RenameCategory { community, category, name } => server(server::Msg::RenameCategory { community, category, name }),
            Ask::DeleteCategory { community, category, name } => server(server::Msg::DeleteCategory { community, category, name }),
            Ask::StepChannel { community, channel, up } => server(server::Msg::Layout(community, LayoutOp::StepChannel { channel, up })),
            Ask::StepCategory { community, category, up } => server(server::Msg::Layout(community, LayoutOp::StepCategory { category, up })),
            Ask::MoveToCategory { community, channel, category } => server(server::Msg::Layout(community, LayoutOp::MoveTo { channel, category })),
            Ask::EditChannel { community, channel } => server(server::Msg::EditChannel { community, channel }),
            Ask::Invite(community) => server(server::Msg::Invite(community)),
            Ask::ServerIcon(community) | Ask::ClaimHandle(community) => server(server::Msg::OpenSettingsAt(community, Section::Profile)),
            // The shell asked already: leave without the area's own second question. The area's `Left` forgets the
            // server's mutes.
            Ask::LeaveServer { community, .. } => server(server::Msg::Confirmed(server::Ask::Leave { community })),
            Ask::JoinVoice { community, channel } => {
                let name = self.store.community().filter(|v| v.id == community).and_then(|v| v.channels.iter().find(|c| c.id == channel)).map(|c| c.name.clone()).unwrap_or_default();
                Message::Calls(calls::Msg::JoinChannel { community, channel, name })
            }
            Ask::StartCall(peer) => Message::Calls(calls::Msg::StartCall(Place::Dm { peer })),
            Ask::Nickname(peer) => {
                // The contact list's name, else the conversation's, else the id's tag.
                let listed = self.store.conversations.value().and_then(|l| l.iter().find(|c| c.peer == peer).map(|c| c.display_name.clone()));
                let name = self.people.name_of(&peer).or(listed).unwrap_or_else(|| peer.parse::<dissent_core::RootId>().map_or_else(|_| peer.clone(), |r| format!("·{}", r.suffix())));
                Message::People(people::Msg::OpenNickname { user: peer, name })
            }
            Ask::UserSettings => Message::Settings(settings::Msg::Open(None)),
            Ask::VoiceSettings => Message::Settings(settings::Msg::Open(Some(settings::Page::Voice))),
            Ask::EditProfile => Message::Settings(settings::Msg::Open(Some(settings::Page::Account))),
            Ask::InviteLinks => Message::People(people::Msg::OpenContactLink),
            Ask::Transfers => Message::Files(files::Msg::Show(Some(files::Page::Transfers))),
            Ask::SavedMessages => Message::Files(files::Msg::Show(Some(files::Page::Saved))),
            Ask::Files(community) => Message::Files(files::Msg::Show(Some(files::Page::Tracker { community }))),
        };
        self.update(msg)
    }

    /// A server was left: its mutes are forgotten, and if it was open the window goes Home.
    pub(super) fn left_server(&mut self, community: String) -> Task<Message> {
        let mut tasks = vec![self.store.refresh_communities().map(Message::Store), self.update(Message::Alerts(alerts::Msg::ForgetCommunity(community.clone())))];
        if self.store.open_community() == Some(community.as_str()) {
            tasks.push(self.navigate(Route::Home));
        }
        Task::batch(tasks)
    }
}
