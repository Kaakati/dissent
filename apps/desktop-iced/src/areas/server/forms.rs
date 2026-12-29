//! The forms of the server area, as plain data: what a draft holds, what changed against the saved values, and why
//! Save refuses. No engine and no widgets here, so every rule is unit-tested.

use std::sync::Arc;

use dissent_core::{ChannelInfo, ChannelPatch, ChannelVisibility, CommunityView};
use dissent_ui_model::server::{self, Slot};

/// A server's banner as the form holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Banner {
    None,
    Preset(u8),
    /// The saved picture, by its path on this device.
    Saved(String),
    /// A cropped picture picked here and not saved yet (JPEG or PNG bytes).
    Upload(Arc<Vec<u8>>),
}

impl Banner {
    pub fn of(view: &CommunityView) -> Self {
        match (&view.banner, view.banner_preset) {
            (Some(path), _) => Banner::Saved(path.clone()),
            (None, Some(p)) if (p as usize) < server::BANNER_PRESETS.len() => Banner::Preset(p),
            _ => Banner::None,
        }
    }
}

/// Server Profile's fields. The icon is not here: it applies at once, as in the web UI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    pub name: String,
    pub banner: Banner,
    pub description: String,
    pub slots: Vec<Slot>,
}

impl Profile {
    pub fn of(view: &CommunityView) -> Self {
        let traits: Vec<(String, String)> = view.traits.iter().map(|t| (t.emoji.clone(), t.label.clone())).collect();
        Self { name: view.name.clone(), banner: Banner::of(view), description: view.description.clone(), slots: server::slots_of(&traits) }
    }
}

/// What Save Changes publishes: only the parts that changed, one event each.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProfileChanges {
    pub name: Option<String>,
    pub banner: Option<Banner>,
    /// Description and traits (emoji, label).
    pub profile: Option<(String, Vec<(String, String)>)>,
}

impl ProfileChanges {
    pub fn is_empty(&self) -> bool {
        self.name.is_none() && self.banner.is_none() && self.profile.is_none()
    }
}

pub fn profile_changes(saved: &Profile, draft: &Profile) -> ProfileChanges {
    let mut out = ProfileChanges::default();
    if draft.name.trim() != saved.name {
        out.name = Some(draft.name.trim().to_string());
    }
    if draft.banner != saved.banner {
        out.banner = Some(draft.banner.clone());
    }
    let traits = server::traits_of(&draft.slots);
    if draft.description.trim() != saved.description.trim()
        || traits != server::traits_of(&saved.slots)
        || draft.slots.iter().any(server::unlabelled)
    {
        out.profile = Some((draft.description.trim().to_string(), traits));
    }
    out
}

/// Why Save Changes refuses, as the toast it shows.
pub fn profile_problem(changes: &ProfileChanges, draft: &Profile) -> Option<&'static str> {
    if changes.name.as_deref() == Some("") {
        return Some(server::EMPTY_NAME_TOAST);
    }
    if draft.slots.iter().any(server::unlabelled) {
        return Some(server::UNLABELLED_TOAST);
    }
    None
}

/// A form that follows its saved values: when the engine reports new ones, the draft is replaced by them (a save
/// leaves nothing to save); edits are kept while the saved values stay the same.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Follow<T> {
    pub saved: T,
    pub draft: T,
}

impl<T: Clone + PartialEq> Follow<T> {
    pub fn new(saved: T) -> Self {
        Self { draft: saved.clone(), saved }
    }

    /// Takes newly read saved values. Returns true when they differed, so the draft was reset to them.
    pub fn follow(&mut self, saved: T) -> bool {
        if saved == self.saved {
            return false;
        }
        self.draft = saved.clone();
        self.saved = saved;
        true
    }

    pub fn reset(&mut self) {
        self.draft = self.saved.clone();
    }

    pub fn dirty(&self) -> bool {
        self.draft != self.saved
    }
}

/// Channel Overview's fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Channel {
    pub name: String,
    pub voice: bool,
    pub slowmode_s: u32,
    /// `default`, `spoiler` or `age`.
    pub visibility: String,
    pub bitrate_kbps: u32,
    pub user_limit: u32,
    /// A relay URL, or empty for automatic.
    pub relay: String,
}

impl Channel {
    pub fn of(c: &ChannelInfo) -> Self {
        Self {
            name: c.name.clone(),
            voice: c.voice,
            slowmode_s: c.slowmode_s,
            visibility: c.visibility.to_string(),
            bitrate_kbps: c.bitrate_kbps,
            user_limit: c.user_limit,
            relay: c.relay.clone(),
        }
    }

    pub fn set_name(&mut self, typed: &str) {
        self.name = server::take_chars(&server::clean_channel_name(typed, self.voice), server::MAX_CHANNEL_NAME);
    }
}

pub fn visibility_of(name: &str) -> ChannelVisibility {
    match name {
        "spoiler" => ChannelVisibility::Spoiler,
        "age" => ChannelVisibility::AgeRestricted,
        _ => ChannelVisibility::Default,
    }
}

/// The engine patch for what changed: only those fields.
pub fn channel_patch(saved: &Channel, draft: &Channel) -> ChannelPatch {
    let changed = |a: &str, b: &str| (a != b).then(|| b.to_string());
    ChannelPatch {
        name: changed(&saved.name, draft.name.trim()),
        slowmode_s: (saved.slowmode_s != draft.slowmode_s).then_some(draft.slowmode_s),
        visibility: (saved.visibility != draft.visibility).then(|| visibility_of(&draft.visibility)),
        bitrate_kbps: (saved.bitrate_kbps != draft.bitrate_kbps).then_some(draft.bitrate_kbps),
        user_limit: (saved.user_limit != draft.user_limit).then_some(draft.user_limit),
        relay: changed(&saved.relay, &draft.relay),
    }
}

/// Who may read a channel, as the picker edits it: roles `admin`/`moderator` and member root ids.
#[derive(Clone, Debug, Default)]
pub struct Access {
    pub private: bool,
    pub roles: Vec<String>,
    pub members: Vec<String>,
}

fn same_set(a: &[String], b: &[String]) -> bool {
    a.len() == b.len() && a.iter().all(|x| b.contains(x))
}

impl PartialEq for Access {
    /// Order does not count.
    fn eq(&self, other: &Self) -> bool {
        self.private == other.private && same_set(&self.roles, &other.roles) && same_set(&self.members, &other.members)
    }
}

impl Eq for Access {}

fn toggled(list: &mut Vec<String>, item: &str) {
    match list.iter().position(|x| x == item) {
        Some(i) => {
            list.remove(i);
        }
        None => list.push(item.to_string()),
    }
}

impl Access {
    pub fn of(view: &dissent_core::ChannelAccessView) -> Self {
        Self { private: view.private, roles: view.roles.iter().map(|r| r.to_string()).collect(), members: view.members.clone() }
    }

    /// Ticks or unticks a role. Admins always read a private channel, so their box does not move.
    pub fn toggle_role(&mut self, role: &str) {
        if !dissent_ui_model::moderation::access_role_fixed(role) {
            toggled(&mut self.roles, role);
        }
    }

    pub fn toggle_member(&mut self, root: &str) {
        toggled(&mut self.members, root);
    }

    pub fn has_role(&self, role: &str) -> bool {
        dissent_ui_model::moderation::access_role_fixed(role) || self.roles.iter().any(|r| r == role)
    }

    pub fn engine_roles(&self) -> Vec<dissent_core::Role> {
        self.roles
            .iter()
            .filter_map(|r| match r.as_str() {
                "admin" => Some(dissent_core::Role::Admin),
                "moderator" => Some(dissent_core::Role::Moderator),
                _ => None,
            })
            .collect()
    }
}

/// The Create Channel dialog.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewChannel {
    pub voice: bool,
    pub name: String,
    pub private: bool,
    pub access: Access,
}

impl NewChannel {
    pub fn set_name(&mut self, typed: &str) {
        self.name = server::take_chars(&server::clean_channel_name(typed, self.voice), server::MAX_CHANNEL_NAME);
    }

    /// Switching the type re-cleans the name; a voice channel cannot be private.
    pub fn set_voice(&mut self, voice: bool) {
        self.voice = voice;
        let name = self.name.clone();
        self.set_name(&name);
        if voice {
            self.private = false;
        }
    }

    /// The name Create Channel sends, or `None` while it is empty.
    pub fn ready(&self) -> Option<String> {
        let n = server::clean_channel_name(&self.name, self.voice).trim().to_string();
        (!n.is_empty()).then_some(n)
    }

    /// Whether the channel is made private with the picked readers.
    pub fn private_text(&self) -> bool {
        self.private && !self.voice
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile() -> Profile {
        Profile { name: "Club".into(), banner: Banner::None, description: String::new(), slots: server::slots_of(&[]) }
    }

    #[test]
    fn only_what_changed_is_saved() {
        let saved = profile();
        let mut draft = saved.clone();
        assert!(profile_changes(&saved, &draft).is_empty());
        draft.name = "  Club ".into();
        assert!(profile_changes(&saved, &draft).is_empty(), "spaces around the name are not a change");
        draft.banner = Banner::Preset(6);
        draft.description = "We make things.".into();
        draft.slots[0] = Slot { emoji: "🪵".into(), label: "Woodwork".into() };
        let c = profile_changes(&saved, &draft);
        assert_eq!(c.name, None);
        assert_eq!(c.banner, Some(Banner::Preset(6)));
        assert_eq!(c.profile, Some(("We make things.".into(), vec![("🪵".into(), "Woodwork".into())])));
    }

    #[test]
    fn save_refuses_an_empty_name_and_an_emoji_without_a_label() {
        let saved = profile();
        let mut draft = saved.clone();
        draft.name = "   ".into();
        let c = profile_changes(&saved, &draft);
        assert_eq!(profile_problem(&c, &draft), Some(server::EMPTY_NAME_TOAST));
        draft.name = "Club".into();
        draft.slots[2].emoji = "🎲".into();
        let c = profile_changes(&saved, &draft);
        assert!(c.profile.is_some(), "an emoji alone is unsaved work");
        assert_eq!(profile_problem(&c, &draft), Some(server::UNLABELLED_TOAST));
    }

    #[test]
    fn a_form_follows_new_saved_values_and_keeps_edits_otherwise() {
        let mut f = Follow::new(profile());
        f.draft.name = "Edited".into();
        assert!(f.dirty());
        assert!(!f.follow(profile()), "the same saved values keep the edit");
        assert_eq!(f.draft.name, "Edited");
        let mut renamed = profile();
        renamed.name = "Renamed".into();
        assert!(f.follow(renamed));
        assert_eq!(f.draft.name, "Renamed");
        assert!(!f.dirty());
        f.draft.name = "x".into();
        f.reset();
        assert!(!f.dirty());
    }

    fn channel(voice: bool) -> Channel {
        Channel {
            name: "general".into(),
            voice,
            slowmode_s: 0,
            visibility: "default".into(),
            bitrate_kbps: 64,
            user_limit: 0,
            relay: String::new(),
        }
    }

    #[test]
    fn a_channel_patch_names_only_the_changed_fields_and_names_are_cleaned() {
        let saved = channel(false);
        let mut d = saved.clone();
        d.set_name("Hello World");
        assert_eq!(d.name, "hello-world");
        d.slowmode_s = 60;
        let p = channel_patch(&saved, &d);
        assert_eq!(p.name.as_deref(), Some("hello-world"));
        assert_eq!(p.slowmode_s, Some(60));
        assert_eq!((p.visibility, p.bitrate_kbps, p.user_limit, p.relay), (None, None, None, None));
        d.visibility = "spoiler".into();
        assert_eq!(channel_patch(&saved, &d).visibility, Some(ChannelVisibility::Spoiler));
        let mut v = channel(true);
        v.set_name("Voice Room");
        assert_eq!(v.name, "Voice Room");
    }

    #[test]
    fn the_access_picker_keeps_admins_and_ignores_order() {
        let mut a = Access { private: true, ..Default::default() };
        a.toggle_role("admin");
        assert!(a.roles.is_empty() && a.has_role("admin"), "admins are fixed");
        a.toggle_role("moderator");
        a.toggle_member("m1");
        a.toggle_member("m2");
        let b = Access { private: true, roles: vec!["moderator".into()], members: vec!["m2".into(), "m1".into()] };
        assert_eq!(a, b);
        a.toggle_member("m1");
        assert_ne!(a, b);
        assert_eq!(b.engine_roles(), [dissent_core::Role::Moderator]);
    }

    #[test]
    fn create_channel_cleans_by_type_and_a_voice_channel_is_never_private() {
        let mut n = NewChannel::default();
        assert_eq!(n.ready(), None, "Create Channel is off while the name is empty");
        n.set_name("Hello World");
        n.private = true;
        assert_eq!(n.name, "hello-world");
        assert!(n.private_text());
        n.set_voice(true);
        assert!(!n.private && !n.private_text());
        n.name = "hello-worldLounge".into();
        n.set_voice(false);
        assert_eq!(n.name, "hello-worldlounge");
        assert_eq!(n.ready().as_deref(), Some("hello-worldlounge"));
    }
}
