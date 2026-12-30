//! The new group dialog (`components/dialogs/new-group-dialog.tsx`) and a group's member list
//! (`components/shell/right-panel.tsx` `GroupMembers`).

use dissent_core::{ContactEntry, ConversationSummary};
use dissent_ui_model::people::{group_create_label, group_pick_line, matches_search, GROUP_MIN_PEOPLE, NEW_GROUP_NAME};
use iced::widget::{button, checkbox, column, container, row, text, text_input, Column, Row};
use iced::{Alignment, Element, Length};

use super::rows::{avatar, short_tag};
use super::{Act, Look, Msg, State};
use crate::ui::{fonts, menu, modal, scroll, style, tokens, AvatarSize, Icon, Palette};

#[derive(Clone, Debug, Default)]
pub struct NewGroup {
    pub picked: Vec<String>,
    pub name: String,
    pub query: String,
    pub busy: bool,
    pub error: Option<String>,
    /// People picked from outside the contact list (the DM's person), with their names.
    pub extra: Vec<(String, String)>,
}

#[derive(Clone, Debug)]
pub enum GroupMsg {
    Toggle(String, bool),
    Name(String),
    Query(String),
    Create,
    Cancel,
    Created(Result<String, String>),
}

/// What the dialog asks the area to do.
pub enum Step {
    Stay,
    Cancel,
    Create { name: String, members: Vec<String> },
    Created(String),
}

impl NewGroup {
    pub fn new(preselect: Vec<(String, String)>) -> Self {
        Self { picked: preselect.iter().map(|(id, _)| id.clone()).collect(), name: NEW_GROUP_NAME.into(), extra: preselect, ..Default::default() }
    }

    pub fn update(&mut self, msg: GroupMsg) -> Step {
        match msg {
            GroupMsg::Toggle(id, on) => {
                self.picked.retain(|p| *p != id);
                if on {
                    self.picked.push(id);
                }
            }
            GroupMsg::Name(n) => self.name = n.chars().take(dissent_core::MAX_GROUP_NAME_CHARS).collect(),
            GroupMsg::Query(q) => self.query = q,
            GroupMsg::Cancel => return Step::Cancel,
            GroupMsg::Create => {
                if self.picked.len() < GROUP_MIN_PEOPLE || self.busy {
                    return Step::Stay;
                }
                self.busy = true;
                self.error = None;
                let name = self.name.trim();
                return Step::Create { name: if name.is_empty() { NEW_GROUP_NAME.into() } else { name.into() }, members: self.picked.clone() };
            }
            GroupMsg::Created(Ok(id)) => return Step::Created(id),
            GroupMsg::Created(Err(e)) => {
                self.busy = false;
                self.error = Some(e);
            }
        }
        Step::Stay
    }

    pub fn view<'a>(&'a self, look: Look<'a>, contacts: &'a [ContactEntry]) -> Element<'a, GroupMsg> {
        let kit = look.kit;
        // Contacts first, then the preselected people who are not contacts.
        let mut people: Vec<(&str, &str, Option<&str>)> = contacts.iter().map(|c| (c.root_id.as_str(), c.display_name.as_str(), c.avatar.as_deref())).collect();
        for (id, name) in &self.extra {
            if !contacts.iter().any(|c| &c.root_id == id) {
                people.push((id.as_str(), name.as_str(), None));
            }
        }
        let q = self.query.trim().to_lowercase();
        let mut chips = Row::new().spacing(tokens::S1);
        for (id, name, pic) in people.iter().filter(|(id, ..)| self.picked.iter().any(|p| p == id)) {
            chips = chips.push(
                button(
                    row![avatar(look.images, id, name, *pic, AvatarSize::Xs, None), text(*name).size(tokens::FS_UI), kit.icons.themed(Icon::X, 14.0, |p| p.muted)]
                        .spacing(tokens::S1)
                        .align_y(Alignment::Center),
                )
                .padding([2.0, 6.0])
                .on_press(GroupMsg::Toggle(id.to_string(), false))
                .style(style::button::secondary),
            );
        }
        let (count, ok) = group_pick_line(self.picked.len());
        let mut list = Column::new().spacing(2);
        let shown: Vec<_> = people.iter().filter(|(id, name, _)| matches_search(name, id, &q)).collect();
        for (id, name, pic) in &shown {
            let on = self.picked.iter().any(|p| p == id);
            let id_owned = id.to_string();
            list = list.push(
                button(
                    row![
                        avatar(look.images, id, name, *pic, AvatarSize::Md, None),
                        column![
                            text(*name).size(tokens::FS_UI).font(fonts::MEDIUM).style(style::text::strong),
                            text(format!("·{}", short_tag(id))).size(tokens::FS_META).font(fonts::MONO).style(style::text::muted),
                        ]
                        .width(Length::Fill),
                        checkbox(on).on_toggle(move |v| GroupMsg::Toggle(id_owned.clone(), v)).size(18).style(style::checkbox::default),
                    ]
                    .spacing(tokens::S3)
                    .align_y(Alignment::Center),
                )
                .padding([4.0, tokens::S2])
                .width(Length::Fill)
                .on_press(GroupMsg::Toggle(id.to_string(), !on))
                .style(style::button::row(on)),
            );
        }
        if shown.is_empty() {
            list = list.push(text(if people.is_empty() { "Add a contact first." } else { "No contacts match." }).size(tokens::FS_SM).style(style::text::muted));
        }
        let mut d = modal::dialog("Create a group")
            .description("Pick at least 2 people. Only the people in the group can read it.")
            .close(&kit.icons, GroupMsg::Cancel)
            .wide()
            .push(column![chips, text_input("Type a name or paste an address", &self.query).on_input(GroupMsg::Query).padding([8.0, 10.0]).size(tokens::FS_UI).style(style::input::default)].spacing(tokens::S2))
            .push(
                row![
                    text("CONTACTS").size(tokens::FS_CAPTION).font(fonts::SEMIBOLD).style(style::text::muted).width(Length::Fill),
                    text(count).size(tokens::FS_UI).font(fonts::MEDIUM).style(if ok { style::text::muted } else { warn }),
                ]
                .align_y(Alignment::Center),
            )
            .push(scroll(list).height(Length::Fixed(300.0)))
            .push(
                column![
                    text("GROUP NAME").size(tokens::FS_CAPTION).font(fonts::SEMIBOLD).style(style::text::muted),
                    text_input(NEW_GROUP_NAME, &self.name).on_input(GroupMsg::Name).padding([8.0, 10.0]).size(tokens::FS_UI).style(style::input::default),
                ]
                .spacing(tokens::S1),
            );
        if let Some(e) = &self.error {
            d = d.push(text(e.as_str()).size(tokens::FS_SM).style(style::text::danger));
        }
        d.action(button(text("Cancel").size(tokens::FS_UI).font(fonts::MEDIUM)).padding([10.0, 20.0]).on_press(GroupMsg::Cancel).style(style::button::outline))
            .action(
                button(text(group_create_label(self.picked.len())).size(tokens::FS_UI).font(fonts::SEMIBOLD))
                    .padding([10.0, 20.0])
                    .on_press_maybe((ok && !self.busy).then_some(GroupMsg::Create))
                    .style(style::button::primary),
            )
            .into()
    }
}

fn warn(t: &iced::Theme) -> text::Style {
    text::Style { color: Some(Palette::of(t).warn) }
}

/// A group's members for the right panel, each with its menu (mine has Leave), and the invite and leave buttons.
pub fn group_members_view<'a>(state: &'a State, look: Look<'a>, conv: &'a ConversationSummary) -> Element<'a, Msg> {
    let kit = look.kit;
    let mut col = Column::new().spacing(2).padding(iced::Padding { left: tokens::S2, right: tokens::S2, bottom: tokens::S2, top: tokens::S2 }).width(Length::Fill);
    for m in &conv.members {
        let is_me = look.me == Some(m.root_id.as_str());
        let mut acts = vec![Act::Profile(m.root_id.clone())];
        if !is_me {
            acts.push(Act::Message(m.root_id.clone()));
            acts.push(Act::Verify(m.root_id.clone()));
            acts.push(Act::RemoveFromGroup { id: conv.id.clone(), user: m.root_id.clone() });
        } else {
            acts.push(Act::AskLeaveGroup { id: conv.id.clone(), name: conv.name.clone() });
        }
        let name = row![text(m.display_name.as_str()).size(tokens::FS_UI).font(fonts::MEDIUM).wrapping(text::Wrapping::None).style(style::text::body)].spacing(6).align_y(Alignment::Center);
        let line = row![
            avatar(look.images, &m.root_id, &m.display_name, m.avatar.as_deref(), AvatarSize::Md, None),
            column![name, text(format!("{}·{}", m.display_name.to_lowercase(), short_tag(&m.root_id))).size(tokens::FS_META).font(fonts::MONO).wrapping(text::Wrapping::None).style(style::text::muted)]
                .spacing(2)
                .width(Length::Fill),
        ]
        .spacing(tokens::S3)
        .align_y(Alignment::Center);
        let row_btn = button(container(line).clip(true)).padding([6.0, tokens::S2]).width(Length::Fill).on_press(Msg::ShowCard(Some((m.root_id.clone(), None)))).style(|t, s| {
            let p = Palette::of(t);
            let hovered = matches!(s, button::Status::Hovered | button::Status::Pressed);
            button::Style { background: hovered.then_some(iced::Background::Color(p.hover)), text_color: p.text, border: iced::border::rounded(tokens::R2), ..button::Style::default() }
        });
        let key = format!("gmember:{}:{}", conv.id, m.root_id);
        let k = key.clone();
        let row_el = menu::context(row_btn, state.menu_for(&key), &kit.icons, move |at| Msg::OpenMenu(k.clone(), acts.clone(), at), Msg::Menu);
        col = col.push(super::members::with_card(state, look, row_el, &m.root_id, None));
    }
    let foot = container(
        column![
            button(container(text("Copy group invite link").size(tokens::FS_UI).font(fonts::SEMIBOLD)).center_x(Length::Fill).center_y(tokens::BTN_H))
                .height(tokens::BTN_H)
                .width(Length::Fill)
                .on_press(Msg::Act(Act::CopyGroupInvite(conv.id.clone())))
                .style(style::button::secondary),
            button(container(text("Leave group").size(tokens::FS_UI).font(fonts::SEMIBOLD)).center_x(Length::Fill).center_y(tokens::BTN_H))
                .height(tokens::BTN_H)
                .width(Length::Fill)
                .on_press(Msg::Act(Act::AskLeaveGroup { id: conv.id.clone(), name: conv.name.clone() }))
                .style(|t, s| {
                    let p = Palette::of(t);
                    let hovered = matches!(s, button::Status::Hovered | button::Status::Pressed);
                    button::Style {
                        background: hovered.then_some(iced::Background::Color(p.danger_tint)),
                        text_color: p.danger_text,
                        border: iced::border::Border { color: p.danger_text, width: 1.0, radius: tokens::R2.into() },
                        ..button::Style::default()
                    }
                }),
        ]
        .spacing(tokens::S2),
    )
    .padding(tokens::S4);
    let card = super::members::titled_card(format!("Members — {}", conv.members.len()), scroll(col).height(Length::Fill).into(), Some(foot.into()));
    super::members::right_column(card, tokens::RIGHT_W)
}
