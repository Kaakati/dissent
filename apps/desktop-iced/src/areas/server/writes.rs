//! Every engine write the area makes, as data. [`run`] performs one off the UI thread; its result comes back as
//! `Msg::Wrote` with the write itself, so the area knows what to settle, roll back or follow up.

use std::sync::Arc;

use dissent_core::{
    custom_roles::{self, BotToken}, ChannelInfo, ChannelPatch, CommunityId, CommunitySummary, DeviceId, Engine, HistorySetting, LayoutEntryView,
    ModAction, Role, RootId, Trait,
};
use dissent_ui_model::channel_layout::{self, Entry};
use dissent_ui_model::moderation::Action;
use dissent_ui_model::roles::RoleDraft;

use super::forms::{Banner, ProfileChanges};

#[derive(Clone, Debug)]
pub enum Write {
    CreateServer { name: String, icon: Option<Arc<Vec<u8>>> },
    Join { link: String },
    Leave { community: String },
    SaveProfile { community: String, changes: ProfileChanges },
    SetIcon { community: String, bytes: Option<Arc<Vec<u8>>> },
    SetHistory { community: String, all: bool, confirmed: Vec<String> },
    SetMemberOnly { community: String, on: bool, confirmed: Vec<String> },
    CreateChannel { community: String, name: String, voice: bool, private: Option<(Vec<Role>, Vec<String>)>, category: Option<String> },
    UpdateChannel { community: String, channel: String, patch: ChannelPatch },
    DeleteChannel { community: String, channel: String },
    SetAccess { community: String, channel: String, private: bool, roles: Vec<Role>, members: Vec<String> },
    SetLayout { community: String, entries: Vec<Entry> },
    CreateRole { community: String, draft: RoleDraft },
    UpdateRole { community: String, role: String, draft: RoleDraft },
    DeleteRole { community: String, role: String },
    AssignRole { community: String, user: String, role: String, on: bool },
    CreateBot { community: String, name: String, roles: Vec<String> },
    RemoveBot { community: String, user: String, name: String },
    SetRolesHonored { community: String, on: bool, confirmed: Vec<String> },
    Moderate { community: String, user: String, action: Action },
    GrantStorage { community: String, user: String, granted: bool },
    CreateInvite { community: String, expires_ms: Option<u64>, full: bool },
    RevokeInvite { community: String, id: String },
}

/// What a write hands back.
#[derive(Clone, Debug)]
pub enum Done {
    Unit,
    Server(CommunitySummary),
    Channel(ChannelInfo),
    Role(String),
    Bot(BotToken),
    Link(String),
}

impl Write {
    /// The community the write is about, if any.
    pub fn community(&self) -> Option<&str> {
        match self {
            Write::CreateServer { .. } | Write::Join { .. } => None,
            Write::Leave { community }
            | Write::SaveProfile { community, .. }
            | Write::SetIcon { community, .. }
            | Write::SetHistory { community, .. }
            | Write::SetMemberOnly { community, .. }
            | Write::CreateChannel { community, .. }
            | Write::UpdateChannel { community, .. }
            | Write::DeleteChannel { community, .. }
            | Write::SetAccess { community, .. }
            | Write::SetLayout { community, .. }
            | Write::CreateRole { community, .. }
            | Write::UpdateRole { community, .. }
            | Write::DeleteRole { community, .. }
            | Write::AssignRole { community, .. }
            | Write::CreateBot { community, .. }
            | Write::RemoveBot { community, .. }
            | Write::SetRolesHonored { community, .. }
            | Write::Moderate { community, .. }
            | Write::GrantStorage { community, .. }
            | Write::CreateInvite { community, .. }
            | Write::RevokeInvite { community, .. } => Some(community),
        }
    }

    /// What a failure says, before the engine's reason.
    pub fn failure(&self) -> &'static str {
        match self {
            Write::CreateServer { .. } => "Could not create the server",
            Write::Join { .. } => "Could not join the server",
            Write::Leave { .. } => "Could not leave the server",
            Write::SaveProfile { .. } => "Could not save the server profile",
            Write::SetIcon { .. } => "Could not change the server icon",
            Write::SetHistory { .. } => "Could not change who can read past messages",
            Write::SetMemberOnly { .. } => "Could not change member-only details",
            Write::CreateChannel { .. } => "Could not create the channel",
            Write::UpdateChannel { .. } => "Could not save the channel",
            Write::DeleteChannel { .. } => "Could not delete the channel",
            Write::SetAccess { .. } => "Could not save who can view the channel",
            Write::SetLayout { .. } => "Could not move the channel",
            Write::CreateRole { .. } | Write::UpdateRole { .. } => "Could not save the role",
            Write::DeleteRole { .. } => "Could not delete the role",
            Write::AssignRole { .. } => "Could not change who holds the role",
            Write::CreateBot { .. } => "Could not add the bot",
            Write::RemoveBot { .. } => "Could not remove the bot",
            Write::SetRolesHonored { .. } => "Could not change what roles grant",
            Write::Moderate { .. } => "Could not change the member",
            Write::GrantStorage { .. } => "Could not change the seeder's grant",
            Write::CreateInvite { .. } => "Could not create an invite",
            Write::RevokeInvite { .. } => "Could not revoke the invite",
        }
    }
}

fn id<T: std::str::FromStr>(what: &str, s: &str) -> Result<T, String> {
    s.parse().map_err(|_| format!("bad {what} id"))
}

fn devices(ids: &[String]) -> Result<Vec<DeviceId>, String> {
    ids.iter().map(|d| id("device", d)).collect()
}

/// The layout as the engine takes it: a category with a local key goes without an id, so the engine makes one.
pub fn to_engine(entries: &[Entry]) -> Vec<LayoutEntryView> {
    entries
        .iter()
        .map(|e| match e {
            Entry::Channel(id) => LayoutEntryView::Channel { id: id.clone() },
            Entry::Category(c) => LayoutEntryView::Category {
                id: (!channel_layout::is_local(&c.id)).then(|| c.id.clone()),
                name: c.name.clone(),
                collapsed: c.collapsed,
                channels: c.channels.clone(),
            },
        })
        .collect()
}

pub fn from_engine(entries: &[LayoutEntryView]) -> Vec<Entry> {
    entries
        .iter()
        .map(|e| match e {
            LayoutEntryView::Channel { id } => Entry::Channel(id.clone()),
            LayoutEntryView::Category { id, name, collapsed, channels } => Entry::Category(channel_layout::Category {
                id: id.clone().unwrap_or_default(),
                name: name.clone(),
                collapsed: *collapsed,
                channels: channels.clone(),
            }),
        })
        .collect()
}

/// The entries a server shows now: its layout, or the two built-in groups.
pub fn layout_of(view: &dissent_core::CommunityView) -> Vec<Entry> {
    channel_layout::layout_of(
        view.layout.as_deref().map(from_engine),
        view.channels.iter().map(|c| channel_layout::ChannelRef { id: &c.id, voice: c.voice }),
    )
}

fn mod_action(a: Action) -> ModAction {
    match a {
        Action::Ban => ModAction::Ban,
        Action::Unban => ModAction::Unban,
        Action::GrantModerator => ModAction::GrantModerator,
        Action::RevokeModerator => ModAction::RevokeModerator,
        Action::GrantAdmin => ModAction::GrantAdmin,
        Action::RevokeAdmin => ModAction::RevokeAdmin,
    }
}

/// Performs `w`.
pub async fn run(engine: Engine, w: Write) -> Result<Done, String> {
    run_inner(&engine, w).await.map_err(|e| e.to_string())
}

async fn run_inner(engine: &Engine, w: Write) -> Result<Done, Box<dyn std::error::Error + Send + Sync>> {
    let c = |s: &str| id::<CommunityId>("server", s);
    Ok(match w {
        Write::CreateServer { name, icon } => {
            let summary = engine.create_community(name).await?;
            if let Some(bytes) = icon {
                // The server exists either way; a failed icon is said, and the server still opens.
                if let Err(e) = engine.set_community_icon(c(&summary.id)?, bytes.to_vec()).await {
                    tracing::warn!(error = %e, "could not set the new server's icon");
                }
            }
            Done::Server(summary)
        }
        Write::Join { link } => Done::Server(engine.join_community(link.trim()).await?),
        Write::Leave { community } => {
            engine.leave_community(c(&community)?).await?;
            Done::Unit
        }
        Write::SaveProfile { community, changes } => {
            let cid = c(&community)?;
            if let Some(name) = changes.name {
                engine.rename_community(cid, name).await?;
            }
            match changes.banner {
                Some(Banner::None) => engine.clear_community_banner(cid).await?,
                Some(Banner::Preset(p)) => engine.set_community_banner_preset(cid, p).await?,
                Some(Banner::Upload(bytes)) => engine.set_community_banner(cid, bytes.to_vec()).await?,
                Some(Banner::Saved(_)) | None => {}
            }
            if let Some((description, traits)) = changes.profile {
                let traits = traits.into_iter().map(|(emoji, label)| Trait { emoji, label }).collect();
                engine.set_community_profile(cid, description, traits).await?;
            }
            Done::Unit
        }
        Write::SetIcon { community, bytes } => {
            match bytes {
                Some(b) => engine.set_community_icon(c(&community)?, b.to_vec()).await?,
                None => engine.clear_community_icon(c(&community)?).await?,
            }
            Done::Unit
        }
        Write::SetHistory { community, all, confirmed } => {
            let setting = if all { HistorySetting::All } else { HistorySetting::SinceJoin };
            engine.set_history_visibility_confirmed(c(&community)?, setting, &devices(&confirmed)?).await?;
            Done::Unit
        }
        Write::SetMemberOnly { community, on, confirmed } => {
            engine.set_member_only_confirmed(c(&community)?, on, &devices(&confirmed)?).await?;
            Done::Unit
        }
        Write::CreateChannel { community, name, voice, private, category } => {
            let cid = c(&community)?;
            // A private channel is made in one event, so it is never listed to everyone.
            let info = match (voice, private) {
                (true, _) => engine.create_voice_channel(cid, name).await?,
                (false, Some((roles, members))) => {
                    let members = members.iter().map(|m| id::<RootId>("member", m)).collect::<Result<Vec<_>, _>>()?;
                    engine.create_private_channel(cid, name, roles, members).await?
                }
                (false, None) => engine.create_channel(cid, name).await?,
            };
            // Made from a category's +, it goes at the end of that category.
            if let Some(category) = category {
                let view = engine.community_view(cid)?;
                if view.layout.is_some() {
                    if let Some(entries) = channel_layout::place_new(&layout_of(&view), &info.id, &category) {
                        engine.set_channel_layout(cid, to_engine(&entries)).await?;
                    }
                }
            }
            Done::Channel(info)
        }
        Write::UpdateChannel { community, channel, patch } => {
            engine.update_channel(c(&community)?, id("channel", &channel)?, patch).await?;
            Done::Unit
        }
        Write::DeleteChannel { community, channel } => {
            engine.delete_channel(c(&community)?, id("channel", &channel)?).await?;
            Done::Unit
        }
        Write::SetAccess { community, channel, private, roles, members } => {
            let members = members.iter().map(|m| id::<RootId>("member", m)).collect::<Result<Vec<_>, _>>()?;
            engine.set_channel_access(c(&community)?, id("channel", &channel)?, private, roles, members).await?;
            Done::Unit
        }
        Write::SetLayout { community, entries } => {
            engine.set_channel_layout(c(&community)?, to_engine(&entries)).await?;
            Done::Unit
        }
        Write::CreateRole { community, draft } => Done::Role(engine.create_role(c(&community)?, custom_roles::role_spec(&draft.name, &draft.color, &draft.perms, draft.position)?).await?.to_string()),
        Write::UpdateRole { community, role, draft } => {
            engine.update_role(c(&community)?, id("role", &role)?, custom_roles::role_spec(&draft.name, &draft.color, &draft.perms, draft.position)?).await?;
            Done::Unit
        }
        Write::DeleteRole { community, role } => {
            engine.delete_role(c(&community)?, id("role", &role)?).await?;
            Done::Unit
        }
        Write::AssignRole { community, user, role, on } => {
            engine.assign_role(c(&community)?, id("member", &user)?, id("role", &role)?, on).await?;
            Done::Unit
        }
        Write::CreateBot { community, name, roles } => {
            let roles = roles.iter().map(|r| id("role", r)).collect::<Result<Vec<_>, _>>()?;
            Done::Bot(engine.create_bot(c(&community)?, name, roles).await?)
        }
        Write::RemoveBot { community, user, name } => {
            engine.register_bot(c(&community)?, id("member", &user)?, name, false).await?;
            Done::Unit
        }
        Write::SetRolesHonored { community, on, confirmed } => {
            engine.set_custom_role_perms_confirmed(c(&community)?, on, &devices(&confirmed)?).await?;
            Done::Unit
        }
        Write::Moderate { community, user, action } => {
            engine.moderate(c(&community)?, mod_action(action), id("member", &user)?).await?;
            Done::Unit
        }
        Write::GrantStorage { community, user, granted } => {
            engine.grant_storage(c(&community)?, id("member", &user)?, granted).await?;
            Done::Unit
        }
        Write::CreateInvite { community, expires_ms, full } => Done::Link(if full {
            engine.create_full_invite(c(&community)?).await?
        } else {
            engine.create_invite_until(c(&community)?, expires_ms).await?
        }),
        Write::RevokeInvite { community, id: invite } => {
            engine.revoke_invite(c(&community)?, dissent_core::parse_invite_id(&invite)?).await?;
            Done::Unit
        }
    })
}
