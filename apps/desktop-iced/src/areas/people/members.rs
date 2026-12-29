//! A server's member list for the right panel (`components/shell/right-panel.tsx` `ServerMembers`): "Members — N",
//! then Owner, Admins, Moderators and Members, each "Label — n", banned members left out. A row opens the profile; a
//! right-click opens the member menu with the same actions the card offers.

use dissent_core::{CommunityView, MemberInfo, Presence};
use dissent_ui_model::moderation;
use dissent_ui_model::people::{group_heading, Role};
use iced::widget::{button, container, row, text, Column};
use iced::{Alignment, Element, Length};

use super::rows::avatar;
use super::{Act, Look, Msg, State};
use crate::ui::{fonts, menu, scroll, style, tokens, AvatarSize, Icon, Palette};

/// The actions on a member, as the card offers them: none but Profile on yourself.
pub fn member_acts(community: &CommunityView, m: &MemberInfo, me: Option<&str>) -> Vec<Act> {
    let is_me = me == Some(m.root_id.as_str());
    let mut acts = vec![Act::Profile(m.root_id.clone())];
    if is_me {
        return acts;
    }
    acts.push(Act::Message(m.root_id.clone()));
    acts.push(Act::Verify(m.root_id.clone()));
    acts.extend(
        moderation::actions(&community.my_role, &m.role, m.banned, is_me)
            .into_iter()
            .map(|action| Act::Moderate { community: community.id.clone(), user: m.root_id.clone(), action }),
    );
    acts
}

/// Members grouped as the panel shows them: each role with its members, by name.
pub fn grouped(community: &CommunityView) -> Vec<(Role, Vec<&MemberInfo>)> {
    let mut groups: Vec<(Role, Vec<&MemberInfo>)> = [Role::Owner, Role::Admin, Role::Moderator, Role::Member].into_iter().map(|r| (r, Vec::new())).collect();
    for m in community.members.iter().filter(|m| !m.banned) {
        let role = Role::parse(&m.role);
        if let Some((_, list)) = groups.iter_mut().find(|(r, _)| *r == role) {
            list.push(m);
        }
    }
    for (_, list) in &mut groups {
        list.sort_by_key(|m| m.display_name.to_lowercase());
    }
    groups.retain(|(_, l)| !l.is_empty());
    groups
}

pub fn members_view<'a>(state: &'a State, look: Look<'a>, community: &'a CommunityView) -> Element<'a, Msg> {
    let kit = look.kit;
    let total = community.members.iter().filter(|m| !m.banned).count();
    let mut col = Column::new().spacing(1).padding([tokens::S3, tokens::S2]).width(Length::Fill);
    col = col.push(container(text(format!("Members — {total}")).size(tokens::FS_UI).font(fonts::SEMIBOLD).style(style::text::strong)).padding([tokens::S2, tokens::S2]));
    for (role, list) in grouped(community) {
        col = col.push(
            container(text(group_heading(role, list.len()).to_uppercase()).size(tokens::FS_CAPTION).font(fonts::SEMIBOLD).style(style::text::muted))
                .padding(iced::Padding { top: tokens::S4, right: tokens::S2, bottom: tokens::S1, left: tokens::S2 }),
        );
        for m in list {
            let name_style = move |t: &iced::Theme| {
                let p = Palette::of(t);
                text::Style {
                    color: Some(match role {
                        Role::Owner => p.role_owner,
                        Role::Admin => p.role_admin,
                        _ => p.text,
                    }),
                }
            };
            let mut line = row![
                avatar(look.images, &m.root_id, &m.display_name, m.avatar.as_deref(), AvatarSize::Md, Some(m.status)),
                text(m.display_name.as_str()).size(tokens::FS_UI).font(fonts::MEDIUM).style(name_style).width(Length::Fill),
            ]
            .spacing(tokens::S3)
            .align_y(Alignment::Center);
            if m.relay_host {
                line = line.push(kit.icons.themed(Icon::Radio, tokens::ICON_SM, |p| p.link));
            }
            if m.bot {
                line = line.push(kit.icons.themed(Icon::Bot, tokens::ICON_SM, |p| p.muted));
            }
            let faded = m.status == Presence::Offline;
            let row_btn = button(container(line).height(tokens::ROW_MEMBER - 4.0).align_y(Alignment::Center))
                .padding([2.0, tokens::S2])
                .width(Length::Fill)
                .on_press(Msg::ShowProfile { user: m.root_id.clone(), community: Some(community.id.clone()) })
                .style(move |t, s| {
                    let mut st = style::button::row(false)(t, s);
                    if faded {
                        st.text_color = Palette::of(t).muted;
                    }
                    st
                });
            let key = format!("member:{}", m.root_id);
            let acts = member_acts(community, m, look.me);
            let k = key.clone();
            col = col.push(menu::context(row_btn, state.menu_for(&key), &kit.icons, move |at| Msg::OpenMenu(k.clone(), acts.clone(), at), Msg::Menu));
        }
    }
    container(scroll(col).height(Length::Fill)).width(tokens::RIGHT_W).height(Length::Fill).style(|t| style::container::surface(Palette::of(t), Palette::of(t).sidebar)).into()
}
