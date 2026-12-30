//! A server's member list for the right panel (`components/shell/right-panel.tsx` `ServerMembers`): "Members — N",
//! then Owner, Admins, Moderators and Members, each "Label — n", banned members left out. A row opens the profile; a
//! right-click opens the member menu with the same actions the card offers.

use dissent_core::{CommunityView, MemberInfo};
use dissent_ui_model::moderation;
use dissent_ui_model::people::{group_heading, Role};
use iced::widget::{container, text, Column};
use iced::{Alignment, Element, Length};

use super::rows::avatar;
use super::{Act, Look, Msg, State};
use crate::ui::atoms::ButtonKind;
use crate::ui::molecules::ListRow;
use crate::ui::organisms::{right_column, titled_card};
use crate::ui::{atoms::scroll, fonts, organisms::menu, style, tokens, AvatarSize, Icon};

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

/// `anchor` with the profile card beside it while the card is open on `user` (`profile-card.tsx`: next to the click,
/// kept in the window; Escape and a click outside close it).
pub fn with_card<'a>(state: &'a State, look: Look<'a>, anchor: Element<'a, Msg>, user: &'a str, community: Option<&'a str>) -> Element<'a, Msg> {
    let open = state.card.as_ref().is_some_and(|c| c.is_member(user, community));
    if !open {
        return anchor;
    }
    crate::ui::anchored::Anchored::new(anchor)
        .panel(Some(super::profile::profile_card(state, look, user, community)))
        .placement(crate::ui::Placement::Side { side: crate::ui::Side::Left, align: crate::ui::Align::Start, gap: tokens::S4 })
        .on_dismiss(Msg::ShowCard(None))
        .on_key(|key, _| matches!(key, iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape)).then_some(Msg::ShowCard(None)))
        .into()
}

pub fn members_view<'a>(state: &'a State, look: Look<'a>, community: &'a CommunityView) -> Element<'a, Msg> {
    let kit = look.kit;
    let total = community.members.iter().filter(|m| !m.banned).count();
    let mut col = Column::new().spacing(2).padding(iced::Padding { left: tokens::S2, right: tokens::S2, bottom: tokens::S2, top: 0.0 }).width(Length::Fill);
    for (role, list) in grouped(community) {
        // `h-10 items-end pt-s-5`: the heading sits at the bottom of a 40 px row.
        col = col.push(
            container(text(group_heading(role, list.len()).to_uppercase()).size(tokens::FS_META).font(fonts::SEMIBOLD).style(style::text::muted))
                .height(40)
                .padding(iced::Padding { left: tokens::S2, right: tokens::S2, bottom: 0.0, top: 0.0 })
                .align_y(Alignment::End),
        );
        for m in list {
            let name_color = match role {
                Role::Owner => style::text::of(|p| p.role_owner),
                Role::Admin => style::text::of(|p| p.role_admin),
                Role::Moderator => style::text::of(|p| p.role_mod),
                _ => style::text::of(|p| p.text),
            };
            let pic = avatar(look.images, &m.root_id, &m.display_name, m.avatar.as_deref(), AvatarSize::Md, Some(m.status));
            let name = text(m.display_name.as_str()).size(tokens::FS_UI).font(fonts::MEDIUM).wrapping(text::Wrapping::None).style(name_color).width(Length::Fill);
            let mut line = ListRow::new(pic, name, ButtonKind::Item { hovered: false, flat: false })
                .height(tokens::ROW_MEMBER)
                .on_press(Msg::ShowCard(Some(super::Card::member(m.root_id.clone(), Some(community.id.clone())))));
            if m.relay_host {
                line = line.trail(container(kit.icons.themed(Icon::Radio, 12.0, |p| p.link)).center(20).style(style::container::patch(|p| p.elevated, 10.0)));
            }
            if m.bot {
                line = line.trail(kit.icons.themed(Icon::Bot, tokens::ICON_SM, |p| p.muted));
            }
            if let Some(h) = &m.handle {
                line = line.trail(text(format!("@{h}")).size(tokens::FS_META).wrapping(text::Wrapping::None).style(style::text::muted));
            }
            let row_btn = line.into_button();
            let key = format!("member:{}", m.root_id);
            let acts = member_acts(community, m, look.me);
            let k = key.clone();
            let row_el = menu::context(row_btn, state.menu_for(&key), &kit.icons, move |at| Msg::OpenMenu(k.clone(), acts.clone(), at), Msg::Menu);
            col = col.push(with_card(state, look, row_el, &m.root_id, Some(community.id.as_str())));
        }
    }
    right_column(titled_card(format!("Members — {total}"), scroll(col).height(Length::Fill).into(), None), tokens::RIGHT_W)
}
