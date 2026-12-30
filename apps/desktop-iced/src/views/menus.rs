//! The shell's menus, as the web UI builds them: the server menu (rail and header, `server-rail-menu.tsx`), the
//! channel list's, a channel's and a category's (`channel-tree.tsx`), a conversation's (`conversation-menu.tsx`), the
//! "+" by Direct Messages, and the status menu (`user-bar.tsx`).

use dissent_core::Notify;
use dissent_ui_model::channel_layout::{self, Entry as LayoutEntry};
use dissent_ui_model::people::{mute_label, StatusChoice, CONVERSATION_MUTES, SERVER_MUTES, STATUS_DURATIONS};
use dissent_ui_model::time::Locale;

use super::shell::{conv_key, Act, Around, Ask, MenuFor};
use super::snapshot::Snapshot;
use crate::areas::people;
use crate::areas::settings::voice as settings_voice;
use crate::ui::{Entry, Icon, Item};
use dissent_app::voice::{AudioDevices, DeviceEntry};
use dissent_app::voice_settings::VoiceSettings;

fn ask(a: Ask) -> Act {
    Act::Ask(a)
}

pub fn entries(for_: &MenuFor, around: Around<'_>, snap: Option<&Snapshot>, now: u64) -> Vec<Entry<Act>> {
    match for_ {
        MenuFor::Server(c) | MenuFor::Header(c) => server(c, around, snap, now),
        MenuFor::ChannelList(c) => channel_list(c, around, snap),
        MenuFor::Channel(c, ch) => channel(c, ch, around),
        MenuFor::Category(c, cat) => category(c, cat, around),
        MenuFor::Conversation(key) => conversation(key, around, snap),
        MenuFor::NewConversation => vec![
            Item::new("Add contact", Act::OpenAddContact).icon(Icon::UserPlus).into(),
            Item::new("Create a group", Act::NewGroup).icon(Icon::Users).into(),
        ],
        MenuFor::Status => status(snap),
        // Built from the devices and voice settings the shell reads when the chevron is pressed: [`devices`].
        MenuFor::Mic | MenuFor::Output => Vec::new(),
    }
}

/// A device's icon (`deviceIcon` in `voice-menus.tsx`): a headset gets headphones and a display a monitor; anything
/// else the microphone or speaker of its direction.
fn device_icon(kind: Option<&str>, input: bool) -> Icon {
    match kind {
        Some("headset") => Icon::Headphones,
        Some("display") => Icon::Monitor,
        _ if input => Icon::Mic,
        _ => Icon::Volume2,
    }
}

/// The microphone or output menu (`openInputMenu`, `openOutputMenu` in `voice-menus.tsx`): the device picker (the
/// system default first, then each device, as radios), for the microphone the input profile, then a slot for the
/// volume slider the panel draws, and Voice Settings. `devices` is `None` until listed (or in tests, where no device
/// is ever listed).
pub fn devices(input: bool, devices: Option<&AudioDevices>, settings: &VoiceSettings) -> Vec<Entry<Act>> {
    let (list, chosen, default_name): (&[DeviceEntry], Option<&String>, Option<&String>) = match devices {
        Some(d) if input => (&d.inputs, d.input.as_ref(), d.default_input.as_ref()),
        Some(d) => (&d.outputs, d.output.as_ref(), d.default_output.as_ref()),
        None => (&[], None, None),
    };
    let default_entry = list.iter().find(|d| d.is_default);
    let mut picker: Vec<Entry<Act>> = Vec::new();
    let system = Item::new(settings_voice::system_label(None), Act::Device { input, name: None }).icon(device_icon(default_entry.map(|d| d.kind), input)).radio(chosen.is_none());
    picker.push(match default_entry.map(|d| d.name.as_str()).or(default_name.map(String::as_str)) {
        Some(n) => system.subtitle(n).into(),
        None => system.into(),
    });
    for d in list {
        let item = Item::new(d.name.as_str(), Act::Device { input, name: Some(d.name.clone()) }).icon(device_icon(Some(d.kind), input)).radio(chosen == Some(&d.name));
        picker.push(match &d.subtitle {
            Some(sub) => item.subtitle(sub.as_str()).into(),
            None => item.into(),
        });
    }
    let shown = chosen.cloned().or_else(|| default_entry.map(|d| d.name.clone())).unwrap_or_else(|| settings_voice::system_label(None));
    let mut out: Vec<Entry<Act>> = vec![Item::submenu(if input { "Input Device" } else { "Output Device" }, picker).subtitle(shown).icon(if input { Icon::Mic } else { Icon::Headphones }).into()];
    if input {
        let profiles = settings_voice::PROFILES.iter().map(|(p, label, sub)| Item::new(*label, Act::InputProfile(*p)).subtitle(*sub).radio(settings.profile == *p).into()).collect();
        let current = settings_voice::PROFILES.iter().find(|(p, ..)| *p == settings.profile).map_or("Voice Isolation", |(_, l, _)| *l);
        out.push(Item::submenu("Input Profile", profiles).subtitle(current).icon(Icon::Mic).into());
    }
    out.push(Entry::header(""));
    out.push(Entry::Separator);
    out.push(Item::new("Voice Settings", ask(Ask::VoiceSettings)).icon(Icon::Settings).into());
    out
}

fn can_manage(role: &str) -> bool {
    dissent_ui_model::moderation::may_manage(role)
}

fn server(c: &str, around: Around<'_>, snap: Option<&Snapshot>, now: u64) -> Vec<Entry<Act>> {
    let summary = around.store.communities.value().and_then(|l| l.iter().find(|s| s.id == c));
    let name = summary.map_or("this server", |s| s.name.as_str());
    let role = summary.map_or("member", |s| s.my_role.as_str());
    let prefs = snap.map(|s| s.prefs(c)).unwrap_or_default();
    let ui_prefs = dissent_ui_model::mutes::ServerPrefs {
        muted_until: prefs.muted_until,
        notify: match prefs.notify {
            Notify::All => dissent_ui_model::mutes::Notify::All,
            Notify::Mentions => dissent_ui_model::mutes::Notify::Mentions,
            Notify::Nothing => dissent_ui_model::mutes::Notify::Nothing,
        },
        suppress_everyone: prefs.suppress_everyone,
        hide_muted_channels: prefs.hide_muted_channels,
    };
    let id = c.to_string();
    let mut mute: Vec<Entry<Act>> = Vec::new();
    if prefs.is_muted(now) {
        mute.push(Item::new("Unmute Server", Act::UnmuteServer(id.clone())).into());
        mute.push(Entry::Separator);
    }
    mute.extend(SERVER_MUTES.iter().map(|(label, d)| Item::new(*label, Act::MuteServer(id.clone(), *d)).into()));
    let notify: Vec<Entry<Act>> = vec![
        Item::new("All Messages", Act::Notify(id.clone(), Notify::All)).radio(prefs.notify == Notify::All).into(),
        Item::new("Only @mentions", Act::Notify(id.clone(), Notify::Mentions)).radio(prefs.notify == Notify::Mentions).into(),
        Item::new("Nothing", Act::Notify(id.clone(), Notify::Nothing)).radio(prefs.notify == Notify::Nothing).into(),
        Entry::Separator,
        Item::new("Suppress @everyone", Act::SuppressEveryone(id.clone(), !prefs.suppress_everyone)).checked(prefs.suppress_everyone).into(),
    ];
    let mut out: Vec<Entry<Act>> = vec![
        Item::new("Mark As Read", Act::MarkServerRead(id.clone())).icon(Icon::Check).into(),
        Item::new("Invite to Server", ask(Ask::Invite(id.clone()))).icon(Icon::UserPlus).into(),
        Entry::Separator,
        {
            let item = Item::submenu("Mute Server", mute).icon(Icon::BellOff);
            if prefs.is_muted(now) { item.subtitle(ui_prefs.mute_subtitle(now, &chrono::Local, Locale::EnUs)) } else { item }
        }
        .into(),
        Item::submenu("Notification Settings", notify).icon(Icon::Bell).subtitle(ui_prefs.notify_label()).into(),
        Item::new("Hide Muted Channels", Act::HideMuted(id.clone(), !prefs.hide_muted_channels)).checked(prefs.hide_muted_channels).into(),
    ];
    if can_manage(role) {
        let pages = ["Server Profile", "Privacy", "Boosts", "Members", "Invites", "Bans"];
        out.push(Entry::Separator);
        out.push(
            Item::submenu(
                "Server Settings",
                pages.iter().map(|p| Item::new(*p, ask(Ask::ServerSettings { community: id.clone(), page: Some(p) })).into()).collect(),
            )
            .icon(Icon::Settings)
            .into(),
        );
        out.push(Item::new("Create Channel", ask(Ask::CreateChannel { community: id.clone(), voice: false, category: None })).icon(Icon::Plus).into());
        out.push(Item::new("Create Category", ask(Ask::CreateCategory(id.clone()))).icon(Icon::FolderPlus).into());
        out.push(Item::new("Server Icon", ask(Ask::ServerIcon(id.clone()))).icon(Icon::Image).into());
    }
    out.push(Entry::Separator);
    out.push(Item::new("Claim Handle", ask(Ask::ClaimHandle(id.clone()))).icon(Icon::AtSign).into());
    out.push(Item::new("Copy Server Address", Act::CopyServerAddress(id.clone())).icon(Icon::Copy).into());
    if role != "owner" {
        out.push(Item::new("Leave Server", Act::AskLeaveServer(id, name.to_string())).icon(Icon::LogOut).danger().into());
    }
    out
}

fn channel_list(c: &str, around: Around<'_>, snap: Option<&Snapshot>) -> Vec<Entry<Act>> {
    let id = c.to_string();
    let hide = snap.is_some_and(|s| s.prefs(c).hide_muted_channels);
    let manage = super::shell::open_view(around.store, c).is_some_and(|v| v.can_manage_channels);
    let mut out: Vec<Entry<Act>> = vec![Item::new("Hide Muted Channels", Act::HideMuted(id.clone(), !hide)).checked(hide).into(), Entry::Separator];
    if manage {
        out.push(Item::new("Create Channel", ask(Ask::CreateChannel { community: id.clone(), voice: false, category: None })).icon(Icon::Plus).into());
        out.push(Item::new("Create Category", ask(Ask::CreateCategory(id.clone()))).icon(Icon::FolderPlus).into());
    }
    out.push(Item::new("Invite to Server", ask(Ask::Invite(id))).icon(Icon::UserPlus).into());
    out
}

fn layout(c: &str, around: Around<'_>) -> Vec<LayoutEntry> {
    let Some(view) = super::shell::open_view(around.store, c) else { return Vec::new() };
    super::parts::layout_of(view)
}

fn channel(c: &str, ch: &str, around: Around<'_>) -> Vec<Entry<Act>> {
    let view = super::shell::open_view(around.store, c);
    let manage = view.is_some_and(|v| v.can_manage_channels);
    let voice = view.and_then(|v| v.channels.iter().find(|x| x.id == ch)).is_some_and(|x| x.voice);
    let key = dissent_ui_model::unread::channel_key(c, ch);
    let (cid, chid) = (c.to_string(), ch.to_string());
    let mut out: Vec<Entry<Act>> = Vec::new();
    if !voice {
        out.push(Item::new("Mark As Read", Act::MarkChannelRead(cid.clone(), chid.clone())).icon(Icon::Check).into());
        if around.alerts.is_muted(&key) {
            out.push(Item::new("Unmute Channel", Act::UnmuteConversation(key)).icon(Icon::Bell).into());
        } else {
            out.push(
                Item::submenu("Mute Channel", CONVERSATION_MUTES.iter().map(|(l, d)| Item::new(*l, Act::MuteConversation(key.clone(), *d)).into()).collect())
                    .icon(Icon::BellOff)
                    .into(),
            );
        }
        out.push(Entry::Separator);
    }
    if manage {
        let entries = layout(c, around);
        let place = channel_layout::place_of(&entries, ch);
        let in_cat = place.as_ref().and_then(|(cat, _)| cat.clone());
        out.push(Item::new("Move Up", ask(Ask::StepChannel { community: cid.clone(), channel: chid.clone(), up: true })).icon(Icon::ArrowUp).disabled(channel_layout::step_channel(&entries, ch, true).is_none()).into());
        out.push(Item::new("Move Down", ask(Ask::StepChannel { community: cid.clone(), channel: chid.clone(), up: false })).icon(Icon::ArrowDown).disabled(channel_layout::step_channel(&entries, ch, false).is_none()).into());
        let mut cats: Vec<Entry<Act>> = channel_layout::categories_of(&entries)
            .into_iter()
            .map(|cat| Item::new(cat.name.clone(), ask(Ask::MoveToCategory { community: cid.clone(), channel: chid.clone(), category: Some(cat.id.clone()) })).radio(in_cat.as_deref() == Some(cat.id.as_str())).into())
            .collect();
        cats.push(Entry::Separator);
        cats.push(Item::new("No Category", ask(Ask::MoveToCategory { community: cid.clone(), channel: chid.clone(), category: None })).radio(in_cat.is_none()).into());
        out.push(Item::submenu("Move to Category", cats).icon(Icon::FolderInput).into());
        out.push(Entry::Separator);
    }
    out.push(Item::new("Create invite", ask(Ask::Invite(cid.clone()))).icon(Icon::UserPlus).into());
    if manage {
        out.push(Item::new("Edit Channel", ask(Ask::EditChannel { community: cid, channel: chid })).icon(Icon::Settings).into());
    }
    out
}

fn category(c: &str, cat: &str, around: Around<'_>) -> Vec<Entry<Act>> {
    let manage = super::shell::open_view(around.store, c).is_some_and(|v| v.can_manage_channels);
    if !manage {
        return Vec::new();
    }
    let entries = layout(c, around);
    let name = channel_layout::categories_of(&entries).into_iter().find(|x| x.id == cat).map_or_else(String::new, |x| x.name.clone());
    let voice = cat == channel_layout::VIRTUAL_VOICE;
    let (cid, k) = (c.to_string(), cat.to_string());
    let real = !channel_layout::is_local(cat);
    vec![
        Item::new("Create Channel", ask(Ask::CreateChannel { community: cid.clone(), voice, category: real.then(|| k.clone()) })).icon(Icon::Plus).into(),
        Item::new("Create Category", ask(Ask::CreateCategory(cid.clone()))).icon(Icon::FolderPlus).into(),
        Entry::Separator,
        Item::new("Rename Category", ask(Ask::RenameCategory { community: cid.clone(), category: k.clone(), name: name.clone() })).icon(Icon::Pencil).into(),
        Item::new("Move Up", ask(Ask::StepCategory { community: cid.clone(), category: k.clone(), up: true })).icon(Icon::ArrowUp).disabled(channel_layout::step_category(&entries, cat, true).is_none()).into(),
        Item::new("Move Down", ask(Ask::StepCategory { community: cid.clone(), category: k.clone(), up: false })).icon(Icon::ArrowDown).disabled(channel_layout::step_category(&entries, cat, false).is_none()).into(),
        Entry::Separator,
        Item::new("Delete Category", ask(Ask::DeleteCategory { community: cid, category: k, name })).icon(Icon::Trash2).danger().into(),
    ]
}

fn conversation(key: &str, around: Around<'_>, snap: Option<&Snapshot>) -> Vec<Entry<Act>> {
    let Some(conv) = around.store.conversations.value().and_then(|l| l.iter().find(|c| conv_key(c) == key)) else { return Vec::new() };
    let group = conv.kind == "group";
    let name = if group { conv.name.clone() } else { conv.display_name.clone() };
    let pinned = snap.is_some_and(|s| s.pinned(key));
    let k = key.to_string();
    let mut out: Vec<Entry<Act>> = vec![
        Item::new("Mark as read", Act::MarkConversationRead(k.clone())).icon(Icon::Check).disabled(conv.unread == 0).into(),
        Item::new(if pinned { "Remove from favorites" } else { "Add to favorites" }, Act::Pin(k.clone(), !pinned)).icon(if pinned { Icon::PinOff } else { Icon::Pin }).into(),
        Entry::Separator,
    ];
    if group {
        out.push(Item::new("Copy group invite link", Act::People(people::Act::CopyGroupInvite(conv.id.clone()))).icon(Icon::Link).into());
        out.push(Item::new("Leave group", Act::People(people::Act::AskLeaveGroup { id: conv.id.clone(), name: name.clone() })).icon(Icon::LogOut).danger().into());
    } else {
        let peer = conv.peer.clone();
        let ignored = around.people.profile(&peer).is_some_and(|p| p.ignored);
        out.push(Item::new("Profile", Act::People(people::Act::Profile(peer.clone()))).icon(Icon::User).into());
        out.push(Item::new("Start a call", ask(Ask::StartCall(peer.clone()))).icon(Icon::Phone).into());
        out.push(Item::new("Compare safety number", Act::People(people::Act::Verify(peer.clone()))).icon(Icon::ShieldCheck).into());
        out.push(Item::new("Add note", Act::People(people::Act::Profile(peer.clone()))).icon(Icon::Pencil).subtitle("Only visible to you").into());
        out.push(Item::new("Set nickname", ask(Ask::Nickname(peer.clone()))).icon(Icon::UserRound).into());
        out.push(Item::new("Copy contact link", Act::People(people::Act::CopyContactLink(peer.clone()))).icon(Icon::Link).into());
        out.push(Item::new("Copy user address", Act::People(people::Act::CopyAddress(peer.clone()))).icon(Icon::Copy).into());
        out.push(Item::new("Close DM", Act::CloseConversation(k.clone())).icon(Icon::X).into());
        out.push(Entry::Separator);
        out.push(Item::new("Add friends to group", Act::People(people::Act::NewGroupWith(vec![(peer.clone(), name.clone())]))).icon(Icon::UserPlus).into());
        out.push(Item::new("Remove contact", Act::People(people::Act::AskRemove { user: peer.clone(), name: name.clone() })).icon(Icon::Trash2).into());
        out.push(
            if ignored {
                Item::new("Unignore", Act::People(people::Act::Unignore(peer.clone())))
            } else {
                Item::new("Ignore", Act::People(people::Act::Ignore(peer.clone()))).subtitle("Hide their messages without telling them")
            }
            .icon(Icon::VolumeX)
            .into(),
        );
        out.push(Item::new("Block", Act::People(people::Act::AskBlock { user: peer, name: name.clone() })).icon(Icon::Ban).danger().into());
    }
    out.push(Entry::Separator);
    if around.alerts.is_muted(key) {
        out.push(Item::new(mute_label(&name, group, true), Act::UnmuteConversation(k)).icon(Icon::Bell).into());
    } else {
        out.push(
            Item::submenu(mute_label(&name, group, false), CONVERSATION_MUTES.iter().map(|(l, d)| Item::new(*l, Act::MuteConversation(k.clone(), *d)).into()).collect())
                .icon(Icon::BellOff)
                .into(),
        );
    }
    out
}

/// The status card's rows (`ProfileMenu` in `user-bar.tsx`): a header slot the card fills with your profile, Edit
/// Profile, and your status, which opens the choices; a timed one opens its durations.
fn status(snap: Option<&Snapshot>) -> Vec<Entry<Act>> {
    let current = match snap.and_then(|s| s.status).map(|(s, _)| s) {
        Some(dissent_core::Status::Idle) => StatusChoice::Idle,
        Some(dissent_core::Status::Dnd) => StatusChoice::Dnd,
        Some(dissent_core::Status::Invisible) => StatusChoice::Invisible,
        _ => StatusChoice::Online,
    };
    let choices = StatusChoice::ALL
        .into_iter()
        .map(|choice| {
            let item = if choice.timed() {
                Item::submenu(choice.label(), STATUS_DURATIONS.iter().map(|(l, d)| Item::new(*l, Act::Status(choice, *d)).into()).collect())
            } else {
                Item::new(choice.label(), Act::Status(choice, None))
            };
            let item = match choice.subtitle() {
                Some(s) => item.subtitle(s),
                None => item,
            };
            item.presence(presence(choice)).into()
        })
        .collect();
    vec![
        Entry::header(""),
        Item::new("Edit Profile", ask(Ask::EditProfile)).icon(Icon::Pencil).into(),
        Item::submenu(current.label(), choices).presence(presence(current)).into(),
    ]
}

fn presence(choice: StatusChoice) -> dissent_core::Presence {
    match choice {
        StatusChoice::Online => dissent_core::Presence::Online,
        StatusChoice::Idle => dissent_core::Presence::Idle,
        StatusChoice::Dnd => dissent_core::Presence::Dnd,
        StatusChoice::Invisible => dissent_core::Presence::Offline,
    }
}
