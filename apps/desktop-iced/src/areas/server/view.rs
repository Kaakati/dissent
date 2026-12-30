//! The server area on screen: Server Settings and Channel Settings as full-window pages, and the area's dialogs as
//! layers for `ui::modal::host`.

use std::path::Path;

use dissent_core::{ChannelInfo, CommunityView, InviteStatus, InviteView, MemberInfo};
use dissent_ui_model::channel_layout::{Entry, VIRTUAL_TEXT, VIRTUAL_VOICE};
use dissent_ui_model::moderation::{self, ACCESS_ROLES};
use dissent_ui_model::roles::{self as role_rules, PERM_LABELS, ROLE_COLORS};
use dissent_ui_model::server as rules;
use iced::widget::{
    button, checkbox, column, container, image, pick_list, radio, row, scrollable, slider, stack, text, text_editor, text_input, toggler, Column, Space,
};
use iced::{border, Alignment, Background, Color, Element, Length, Padding};

use super::forms::{Access, Banner};
use super::{ChannelPage, ChannelSection, Dialog, LayoutOp, Msg, Page, PickFor, Section, ServerPage, State, Tab};
use crate::areas::Cx;
use crate::ui::modal::{self, dialog};
use crate::ui::style::button::Button as B;
use crate::ui::tokens::{BTN_H, FS_BODY, FS_CAPTION, FS_HEAD, FS_META, FS_SM, FS_TITLE, FS_UI, S1, S2, S3, S4, S6, S8, SIDEBAR_W};
use crate::ui::{fonts, layer, style, Avatar, AvatarSize, Icon, ImageKind, Kit, Layer, Palette, Pill};

type El<'a> = Element<'a, Msg>;

// ---- small parts ----

fn label<'a>(t: impl text::IntoFragment<'a>) -> El<'a> {
    text(t).size(FS_CAPTION).font(fonts::BOLD).style(style::text::muted).into()
}

fn muted<'a>(t: impl text::IntoFragment<'a>) -> El<'a> {
    text(t).size(FS_SM).style(style::text::muted).into()
}

fn title<'a>(t: impl text::IntoFragment<'a>) -> El<'a> {
    text(t).size(FS_HEAD).font(fonts::BOLD).style(style::text::strong).into()
}

fn btn<'a>(t: impl text::IntoFragment<'a>, msg: Option<Msg>, kind: fn(&iced::Theme, button::Status) -> button::Style) -> El<'a> {
    button(text(t).size(FS_UI).font(fonts::MEDIUM)).on_press_maybe(msg).padding([S2, S4]).height(BTN_H).style(kind).into()
}

fn icon_btn<'a>(kit: &'a Kit, icon: Icon, tip: &'static str, msg: Option<Msg>) -> El<'a> {
    let b = button(kit.icons.themed(icon, 16.0, |p| p.muted)).on_press_maybe(msg).padding(6).style(style::button::icon);
    crate::ui::popover::tip(b, tip, crate::ui::popover::TipPosition::Top)
}

fn input<'a>(placeholder: &'a str, value: &'a str, on: impl Fn(String) -> Msg + 'a) -> text_input::TextInput<'a, Msg> {
    text_input(placeholder, value).on_input(on).size(FS_UI).padding([S2, S3]).style(style::input::default)
}

fn field<'a>(name: &'a str, body: impl Into<El<'a>>) -> El<'a> {
    column![label(name), body.into()].spacing(S2).into()
}

fn card<'a>(body: impl Into<El<'a>>) -> El<'a> {
    container(body).padding(S4).width(Length::Fill).style(style::container::card).into()
}

fn pill<'a>(t: impl text::IntoFragment<'a>, kind: Pill) -> El<'a> {
    container(text(t).size(FS_CAPTION).font(fonts::SEMIBOLD)).padding([2.0, S2]).style(style::container::pill_of(kind)).into()
}

fn rgb(hex: u32) -> Color {
    Color::from_rgb8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

fn swatch<'a>(color: Color, selected: bool, msg: Msg) -> El<'a> {
    button(Space::new().width(28).height(28))
        .on_press(msg)
        .padding(0)
        .style(move |theme: &iced::Theme, _| {
            let p = crate::ui::Palette::of(theme);
            button::Style {
                background: Some(Background::Color(color)),
                border: border::rounded(6).width(if selected { 2 } else { 0 }).color(p.text_strong),
                ..Default::default()
            }
        })
        .into()
}

/// The bar a page shows while it has unsaved changes. A tried close makes it red.
fn unsaved_bar<'a>(shake: u32, busy: bool, reset: Msg, save: Msg) -> El<'a> {
    let note = text("Careful — you have unsaved changes!").size(FS_UI).font(fonts::MEDIUM);
    let note = if shake > 0 { note.style(style::text::danger) } else { note.style(style::text::strong) };
    container(
        row![note, Space::new().width(Length::Fill), btn("Reset", Some(reset), style::button::link), btn(if busy { "Saving…" } else { "Save Changes" }, (!busy).then_some(save), style::button::primary)]
            .spacing(S3)
            .align_y(Alignment::Center),
    )
    .padding([S2, S4])
    .style(style::container::menu)
    .into()
}

fn picture<'a>(state: &'a State, kind: ImageKind, path: Option<&'a str>) -> Option<&'a image::Handle> {
    path.and_then(|p| state.images().get(kind, Path::new(p)))
}

fn channel_of<'a>(view: &'a CommunityView, id: &str) -> Option<&'a ChannelInfo> {
    view.channels.iter().find(|c| c.id == id)
}

/// A settings page: the section list on the left, the section on the right, Escape closes.
fn shell<'a>(kit: &'a Kit, nav: Column<'a, Msg>, body: El<'a>, bar: Option<El<'a>>) -> El<'a> {
    let nav = container(scrollable(nav.spacing(2).padding([S8, S2])).direction(style::scroll::thin()).style(style::scroll::default))
        .width(SIDEBAR_W)
        .height(Length::Fill)
        .style(|theme: &iced::Theme| style::container::surface(crate::ui::Palette::of(theme), crate::ui::Palette::of(theme).sidebar));
    let mut right = Column::new().width(Length::Fill).height(Length::Fill);
    right = right.push(
        row![Space::new().width(Length::Fill), button(kit.icons.themed(Icon::X, 20.0, |p| p.muted)).on_press(Msg::Close).padding(8).style(style::button::outline)]
            .padding([S4, S6]),
    );
    right = right.push(
        scrollable(container(body).max_width(740).padding([0.0, S8]).width(Length::Fill)).height(Length::Fill).style(style::scroll::default),
    );
    if let Some(bar) = bar {
        right = right.push(container(bar).padding([S3, S8]).max_width(800));
    }
    let main = container(right).width(Length::Fill).height(Length::Fill).style(|theme: &iced::Theme| {
        let p = crate::ui::Palette::of(theme);
        style::container::surface(p, p.chat)
    });
    layer::trap(row![nav, main], Some(Msg::Close))
}

fn nav_item<'a>(name: &'a str, selected: bool, msg: Msg) -> El<'a> {
    button(text(name).size(FS_UI).font(fonts::MEDIUM)).on_press(msg).width(Length::Fill).padding([6.0, S3]).style(style::button::row(selected)).into()
}

fn nav_head<'a>(name: String) -> El<'a> {
    container(text(name).size(FS_CAPTION).font(fonts::BOLD).style(style::text::muted)).padding([S2, S3]).into()
}

// ---- pages ----

pub fn page<'a>(state: &'a State, cx: &Cx<'a>, kit: &'a Kit) -> El<'a> {
    match state.page() {
        Some(Page::Server(p)) => server_page(state, cx, kit, p),
        Some(Page::Channel(p)) => channel_page(state, kit, p),
        None => Space::new().into(),
    }
}

fn loading<'a>() -> El<'a> {
    container(muted("Loading…")).padding(S8).into()
}

fn server_page<'a>(state: &'a State, _cx: &Cx<'a>, kit: &'a Kit, p: &'a ServerPage) -> El<'a> {
    let name = state.view_data().map_or_else(String::new, |v| v.name.to_uppercase());
    let mut nav = Column::new().push(nav_head(name));
    for s in Section::SERVER {
        nav = nav.push(nav_item(s.label(), p.section == s, Msg::Section(s)));
    }
    nav = nav.push(nav_head("PEOPLE".into()));
    for s in Section::PEOPLE {
        nav = nav.push(nav_item(s.label(), p.section == s, Msg::Section(s)));
    }
    if let (Some(v), Some(c)) = (state.view_data(), state.community()) {
        nav = nav.push(Space::new().height(S4)).push(
            button(text("Leave Server").size(FS_UI).font(fonts::MEDIUM).style(style::text::danger))
                .on_press(Msg::LeaveServer { community: c.to_string(), name: v.name.clone() })
                .width(Length::Fill)
                .padding([6.0, S3])
                .style(style::button::row(false)),
        );
    }
    let body = match state.view_data() {
        None => loading(),
        Some(v) => match p.section {
            Section::Profile => profile(state, kit, p, v),
            Section::Privacy => privacy(p, v),
            Section::Channels => channels(state, kit, v),
            Section::Members => members(state, kit, v),
            Section::Roles => roles(state, kit, p, v),
            Section::Invites => invites(state, kit, p.invite_expiry),
            Section::Bans => bans(state, v),
        },
    };
    let bar = p.dirty().then(|| unsaved_bar(p.shake, p.saving, Msg::Reset, Msg::Save));
    shell(kit, nav, column![title(p.section.label()), body].spacing(S6).padding(iced::Padding { bottom: S8, ..iced::Padding::ZERO }).into(), bar)
}

fn profile<'a>(state: &'a State, kit: &'a Kit, p: &'a ServerPage, v: &'a CommunityView) -> El<'a> {
    let Some(form) = &p.profile else { return loading() };
    let d = &form.draft;
    let icon = Avatar::new(&v.id, &v.name).picture(picture(state, ImageKind::Avatar, v.icon.as_deref())).size(AvatarSize::Xl);
    let icon_row = row![
        icon,
        column![
            muted("We recommend a square picture of at least 256 by 256."),
            row![
                btn("Change Icon", (!p.icon_busy).then_some(Msg::Pick(PickFor::Icon)), style::button::secondary),
                btn("Remove", (v.icon.is_some() && !p.icon_busy).then_some(Msg::RemoveIcon), style::button::link),
            ]
            .spacing(S2)
        ]
        .spacing(S2)
    ]
    .spacing(S4)
    .align_y(Alignment::Center);

    let banner_preview: El<'a> = match &d.banner {
        Banner::Saved(path) => match picture(state, ImageKind::Picture, Some(path)) {
            Some(h) => image(h.clone()).width(Length::Fill).height(160).content_fit(iced::ContentFit::Cover).into(),
            None => muted("Loading the banner…"),
        },
        Banner::Upload(_) => muted("A new banner is picked. Save to publish it."),
        Banner::Preset(i) => {
            let (_, a, _) = rules::BANNER_PRESETS[*i as usize];
            container(Space::new().height(120)).width(Length::Fill).style(move |_| container::Style { background: Some(Background::Color(rgb(a))), border: border::rounded(8), ..Default::default() }).into()
        }
        Banner::None => muted("No banner."),
    };
    let mut presets = row![].spacing(S2);
    for (i, (_, a, _)) in rules::BANNER_PRESETS.iter().enumerate() {
        presets = presets.push(swatch(rgb(*a), d.banner == Banner::Preset(i as u8), Msg::Preset(i as u8)));
    }
    let banner = column![
        banner_preview,
        presets,
        row![
            btn("Upload Banner", Some(Msg::Pick(PickFor::Banner)), style::button::secondary),
            btn("Remove Banner", (d.banner != Banner::None).then_some(Msg::RemoveBanner), style::button::link),
        ]
        .spacing(S2),
        muted("16:9, cropped around the centre to 960 by 540."),
    ]
    .spacing(S3);

    let mut traits = Column::new().spacing(S2);
    for (i, slot) in d.slots.iter().enumerate() {
        traits = traits.push(
            row![
                input("🙂", &slot.emoji, move |e| Msg::TraitEmoji(i, e)).width(56),
                input("Label", &slot.label, move |l| Msg::TraitLabel(i, l)).width(Length::Fill),
                icon_btn(kit, Icon::X, "Clear the emoji", (!slot.emoji.is_empty()).then_some(Msg::ClearTraitEmoji(i))),
            ]
            .spacing(S2)
            .align_y(Alignment::Center),
        );
    }
    let history = v.history.as_str();
    let mut hist = Column::new().spacing(S2);
    for (value, text_) in rules::HISTORY {
        let all = value == "all";
        hist = hist.push(
            radio(text_, all, Some(history == "all"), Msg::History).size(16).text_size(FS_UI).style(style::radio::default),
        );
    }
    if v.history_locked {
        hist = hist.push(muted("Set when the server was made, so it cannot change."));
    }
    column![
        field("ICON", icon_row),
        field("NAME", input("Server name", &d.name, Msg::Name).id("server-name")),
        field("BANNER", banner),
        field("TRAITS", traits),
        field(
            "DESCRIPTION",
            column![
                text_editor(&p.description).on_action(Msg::Description).height(110).padding(S3).style(style::input::editor),
                muted(format!("{} / {}", d.description.chars().count(), rules::MAX_DESCRIPTION)),
            ]
            .spacing(S1)
        ),
        field("NEW MEMBERS CAN READ", hist),
    ]
    .spacing(S6)
    .into()
}

fn privacy<'a>(p: &'a ServerPage, v: &'a CommunityView) -> El<'a> {
    let status: El<'a> = match &p.member_only {
        None => muted("Checking the member devices…"),
        Some(Err(e)) => text(e.clone()).size(FS_SM).style(style::text::danger).into(),
        Some(Ok(s)) => {
            let mut c = Column::new().spacing(S2);
            if s.waiting > 0 {
                let offline: Vec<role_rules::GateDevice> = s.offline.iter().map(|d| role_rules::GateDevice { device: d.device.clone(), name: d.name.clone() }).collect();
                let outdated: Vec<role_rules::GateDevice> = s.outdated.iter().map(|d| role_rules::GateDevice { device: d.device.clone(), name: d.name.clone() }).collect();
                c = c.push(muted(role_rules::gate_summary(&offline, &outdated)));
            }
            c.push(btn("Check again", Some(Msg::CheckMemberOnly), style::button::link)).into()
        }
    };
    let on = v.member_only || p.member_only.as_ref().is_some_and(|s| s.as_ref().is_ok_and(|s| s.on));
    card(
        column![
            row![
                column![
                    text("Member-only server details").size(FS_UI).font(fonts::SEMIBOLD).style(style::text::strong),
                    muted("Members, names, roles and channels are sealed so only members can read them."),
                ]
                .spacing(S1)
                .width(Length::Fill),
                toggler(on).on_toggle_maybe((!p.gate_busy).then_some(Msg::MemberOnly)).size(20.0).style(style::toggle::default),
            ]
            .align_y(Alignment::Center)
            .spacing(S4),
            status,
        ]
        .spacing(S3),
    )
}

fn channels<'a>(state: &'a State, kit: &'a Kit, v: &'a CommunityView) -> El<'a> {
    let c = state.community().unwrap_or_default().to_string();
    let can = v.can_manage_channels;
    let entries = state.layout();
    let mut list = Column::new().spacing(S1);
    let channel_row = |id: &str, indent: bool| -> Option<El<'a>> {
        let ch = channel_of(v, id)?;
        let icon = if ch.voice { Icon::Volume2 } else if ch.private { Icon::Lock } else { Icon::Hash };
        let lay = |op: LayoutOp| can.then(|| Msg::Layout(c.clone(), op));
        let id = ch.id.clone();
        Some(
            row![
                Space::new().width(if indent { S6 } else { 0.0 }),
                kit.icons.themed(icon, 16.0, |p| p.muted),
                text(ch.name.clone()).size(FS_UI).style(style::text::body).width(Length::Fill),
                icon_btn(kit, Icon::ArrowUp, "Move up", lay(LayoutOp::StepChannel { channel: id.clone(), up: true })),
                icon_btn(kit, Icon::ArrowDown, "Move down", lay(LayoutOp::StepChannel { channel: id.clone(), up: false })),
                icon_btn(kit, Icon::Settings, "Edit Channel", Some(Msg::EditChannel { community: c.clone(), channel: id })),
            ]
            .spacing(S2)
            .align_y(Alignment::Center)
            .into(),
        )
    };
    for e in &entries {
        match e {
            Entry::Channel(id) => {
                if let Some(r) = channel_row(id, false) {
                    list = list.push(r);
                }
            }
            Entry::Category(k) => {
                let virt = k.id == VIRTUAL_TEXT || k.id == VIRTUAL_VOICE;
                let lay = |op: LayoutOp| (can && !virt).then(|| Msg::Layout(c.clone(), op));
                let voice = k.id == VIRTUAL_VOICE;
                list = list.push(
                    row![
                        text(k.name.to_uppercase()).size(FS_CAPTION).font(fonts::BOLD).style(style::text::muted).width(Length::Fill),
                        icon_btn(kit, Icon::Plus, "Create Channel", can.then(|| Msg::CreateChannel { community: c.clone(), voice, category: (!virt).then(|| k.id.clone()) })),
                        icon_btn(kit, Icon::ArrowUp, "Move up", lay(LayoutOp::StepCategory { category: k.id.clone(), up: true })),
                        icon_btn(kit, Icon::ArrowDown, "Move down", lay(LayoutOp::StepCategory { category: k.id.clone(), up: false })),
                        icon_btn(kit, Icon::Pencil, "Rename", (can && !virt).then(|| Msg::RenameCategory { community: c.clone(), category: k.id.clone(), name: k.name.clone() })),
                        icon_btn(kit, Icon::Trash2, "Delete Category", (can && !virt).then(|| Msg::DeleteCategory { community: c.clone(), category: k.id.clone(), name: k.name.clone() })),
                    ]
                    .spacing(S2)
                    .padding([S2, 0.0])
                    .align_y(Alignment::Center),
                );
                for id in &k.channels {
                    if let Some(r) = channel_row(id, true) {
                        list = list.push(r);
                    }
                }
            }
        }
    }
    let actions = row![
        btn("Create Channel", can.then(|| Msg::CreateChannel { community: c.clone(), voice: false, category: None }), style::button::primary),
        btn("Create Category", can.then(|| Msg::CreateCategory(c.clone())), style::button::secondary),
    ]
    .spacing(S2);
    let mut col = column![actions].spacing(S4);
    if !can {
        col = col.push(muted("Only the owner and admins can change channels."));
    }
    col.push(card(list)).into()
}

fn role_pill<'a>(role: &str) -> Option<El<'a>> {
    match role {
        "owner" => Some(pill("Owner", Pill::Accent)),
        "admin" => Some(pill("Admin", Pill::AccentTint)),
        "moderator" => Some(pill("Moderator", Pill::Success)),
        _ => None,
    }
}

fn member_row<'a>(state: &'a State, v: &'a CommunityView, m: &'a MemberInfo, actions: Vec<El<'a>>) -> El<'a> {
    let (role, banned) = state.member_state(m);
    let mut r = row![
        Avatar::new(&m.root_id, &m.display_name).picture(picture(state, ImageKind::Avatar, m.avatar.as_deref())).size(AvatarSize::Sm),
        column![
            text(m.display_name.clone()).size(FS_UI).font(fonts::MEDIUM).style(style::text::strong),
            text(m.handle.clone().unwrap_or_else(|| m.suffix.clone())).size(FS_CAPTION).style(style::text::faint),
        ]
        .width(Length::Fill),
    ]
    .spacing(S3)
    .align_y(Alignment::Center);
    if let Some(p) = role_pill(&role) {
        r = r.push(p);
    }
    if m.bot {
        r = r.push(pill("Bot", Pill::Neutral));
    }
    if banned {
        r = r.push(pill("Banned", Pill::Danger));
    }
    let _ = v;
    for a in actions {
        r = r.push(a);
    }
    container(r).padding([S2, 0.0]).into()
}

fn members<'a>(state: &'a State, kit: &'a Kit, v: &'a CommunityView) -> El<'a> {
    let c = state.community().unwrap_or_default().to_string();
    let me = state.me();
    let mut list = Column::new().spacing(S1);
    let mut shown = 0;
    for m in v.members.iter().filter(|m| !state.member_state(m).1) {
        shown += 1;
        let (role, banned) = state.member_state(m);
        let mut acts: Vec<El<'a>> = Vec::new();
        for a in moderation::actions(&v.my_role, &role, banned, me == Some(m.root_id.as_str())) {
            let icon = match a {
                moderation::Action::Ban => Icon::Ban,
                moderation::Action::Unban => Icon::Undo2,
                moderation::Action::GrantModerator | moderation::Action::GrantAdmin => Icon::ShieldPlus,
                moderation::Action::RevokeModerator | moderation::Action::RevokeAdmin => Icon::ShieldMinus,
            };
            acts.push(icon_btn(kit, icon, a.label(), Some(Msg::Moderate { community: c.clone(), user: m.root_id.clone(), action: a })));
        }
        if m.storage && moderation::may_manage(&v.my_role) {
            let granted = m.storage_granted;
            acts.push(btn(if granted { "Revoke storage" } else { "Grant storage" }, Some(Msg::Grant { user: m.root_id.clone(), granted: !granted }), style::button::link));
        }
        list = list.push(member_row(state, v, m, acts));
    }
    column![muted(format!("{shown} members")), card(list)].spacing(S3).into()
}

fn bans<'a>(state: &'a State, v: &'a CommunityView) -> El<'a> {
    let c = state.community().unwrap_or_default().to_string();
    let mut list = Column::new().spacing(S1);
    let mut n = 0;
    for m in v.members.iter().filter(|m| state.member_state(m).1) {
        n += 1;
        let (role, _) = state.member_state(m);
        let unban = moderation::can_unban(&v.my_role, &role)
            .then(|| btn("Unban", Some(Msg::Moderate { community: c.clone(), user: m.root_id.clone(), action: moderation::Action::Unban }), style::button::secondary));
        list = list.push(member_row(state, v, m, unban.into_iter().collect()));
    }
    if n == 0 {
        return muted("No one is banned.");
    }
    card(list)
}

fn roles<'a>(state: &'a State, kit: &'a Kit, p: &'a ServerPage, v: &'a CommunityView) -> El<'a> {
    let Some(rv) = state.roles_data() else { return loading() };
    let ed = state.editor();
    let mut list = Column::new().spacing(S1);
    for r in state.roles_shown() {
        let color = role_rules::parse_color(&r.color).map_or(Color::from_rgb8(0x99, 0xaa, 0xb5), rgb);
        let selected = p.role.as_ref().and_then(|f| f.id.as_deref()) == Some(r.id.as_str());
        let count = r.members.iter().filter(|m| state.holds(r, m)).count();
        list = list.push(
            button(
                row![
                    container(Space::new().width(12).height(12)).style(move |_| container::Style { background: Some(Background::Color(color)), border: border::rounded(6), ..Default::default() }),
                    text(r.name.clone()).size(FS_UI).width(Length::Fill),
                    text(role_rules::members_label(count)).size(FS_CAPTION).style(style::text::faint),
                ]
                .spacing(S2)
                .align_y(Alignment::Center),
            )
            .on_press(Msg::SelectRole(Some(r.id.clone())))
            .width(Length::Fill)
            .padding([6.0, S3])
            .style(style::button::row(selected)),
        );
    }
    let honored = card(
        row![
            column![
                text("Roles grant permissions").size(FS_UI).font(fonts::SEMIBOLD).style(style::text::strong),
                muted(match &p.roles_gate {
                    Some((off, out)) if !(off.is_empty() && out.is_empty()) => role_rules::gate_summary(off, out),
                    _ => "When on, holders of a custom role may do what it grants.".to_string(),
                }),
                btn("Check again", Some(Msg::CheckRolesGate), style::button::link),
            ]
            .spacing(S1)
            .width(Length::Fill),
            toggler(rv.honored).on_toggle_maybe((ed.can_manage_roles() && v.my_role == "owner" && !p.gate_busy).then_some(Msg::RolesHonored)).size(20.0).style(style::toggle::default),
        ]
        .spacing(S4)
        .align_y(Alignment::Center),
    );
    let top = row![
        text("Custom roles").size(FS_UI).font(fonts::SEMIBOLD).style(style::text::strong).width(Length::Fill),
        btn("Create Role", ed.can_manage_roles().then_some(Msg::SelectRole(None)), style::button::primary),
    ]
    .align_y(Alignment::Center);
    let mut col = column![honored, top, card(list)].spacing(S4);
    if let Some(f) = &p.role {
        col = col.push(role_editor(state, kit, f, v, &ed));
    }
    col.push(bots(state, kit, p, rv, &ed)).into()
}

fn role_editor<'a>(state: &'a State, _kit: &'a Kit, f: &'a super::RoleForm, v: &'a CommunityView, ed: &role_rules::Editor) -> El<'a> {
    let editable = ed.can_manage_roles() && f.id.as_ref().is_none_or(|_| ed.can_edit(f.draft.position));
    let mut colors = row![].spacing(S2);
    for c in ROLE_COLORS {
        if let Some(hex) = role_rules::parse_color(c) {
            colors = colors.push(swatch(rgb(hex), f.draft.color.eq_ignore_ascii_case(c), Msg::RoleColor(c.to_string())));
        }
    }
    colors = colors.push(input("#rrggbb", &f.draft.color, Msg::RoleColor).width(110));
    let mut perms = Column::new().spacing(S2);
    for (name, label_, hint) in PERM_LABELS {
        let on = f.draft.perms.iter().any(|p| p == name);
        let can = editable && ed.can_grant(name);
        perms = perms.push(
            row![
                column![text(label_).size(FS_UI).style(style::text::strong), text(hint).size(FS_CAPTION).style(style::text::faint)].width(Length::Fill),
                toggler(on).on_toggle_maybe(can.then_some(move |_| Msg::RolePerm(name.to_string()))).size(20.0).style(style::toggle::default),
            ]
            .align_y(Alignment::Center)
            .spacing(S4),
        );
    }
    let mut holders = Column::new().spacing(S1);
    if let (Some(id), Some(rv)) = (&f.id, state.roles_data()) {
        if let Some(role) = rv.roles.iter().find(|r| r.id == *id) {
            for m in v.members.iter().filter(|m| !m.banned) {
                let on = state.holds(role, &m.root_id);
                let user = m.root_id.clone();
                holders = holders.push(
                    checkbox(on)
                        .label(m.display_name.clone())
                        .on_toggle_maybe(editable.then_some(move |on| Msg::AssignRole { user: user.clone(), on }))
                        .size(16)
                        .text_size(FS_UI)
                        .style(style::checkbox::default),
                );
            }
        }
    }
    let mut actions = row![btn(if f.busy { "Saving…" } else { "Save Role" }, (editable && !f.busy).then_some(Msg::SaveRole), style::button::primary)].spacing(S2);
    if f.id.is_some() {
        actions = actions.push(btn("Delete Role", editable.then_some(Msg::DeleteRole), style::button::danger));
    }
    actions = actions.push(btn("Close", Some(Msg::CloseRole), style::button::ghost));
    card(
        column![
            text(if f.id.is_some() { "Edit Role" } else { "New Role" }).size(FS_UI).font(fonts::SEMIBOLD).style(style::text::strong),
            field("ROLE NAME", input("Role name", &f.draft.name, Msg::RoleName)),
            field("COLOUR", colors),
            field("POSITION", column![input("0", &f.position, Msg::RolePosition).width(110), muted(format!("Higher roles rank above lower ones. Yours goes up to {}.", ed.max_position()))].spacing(S1)),
            field("PERMISSIONS", perms),
            field("MEMBERS", if f.id.is_some() { holders.into() } else { muted("Save the role to give it to members.") }),
            actions,
        ]
        .spacing(S4),
    )
}

fn bots<'a>(state: &'a State, kit: &'a Kit, p: &'a ServerPage, rv: &'a dissent_core::custom_roles::RolesView, ed: &role_rules::Editor) -> El<'a> {
    let can = ed.can_manage_bots();
    let mut list = Column::new().spacing(S1);
    for b in &rv.bots {
        list = list.push(
            row![
                kit.icons.themed(Icon::Bot, 16.0, |p| p.muted),
                text(b.name.clone()).size(FS_UI).style(style::text::strong).width(Length::Fill),
                icon_btn(kit, Icon::Trash2, "Remove Bot", can.then(|| Msg::RemoveBot { user: b.root_id.clone(), name: b.name.clone() })),
            ]
            .spacing(S2)
            .align_y(Alignment::Center),
        );
    }
    if rv.bots.is_empty() {
        list = list.push(muted("No bots."));
    }
    let mut roles = row![].spacing(S3);
    for r in state.roles_shown() {
        let on = p.bot_roles.contains(&r.id);
        let id = r.id.clone();
        roles = roles.push(checkbox(on).label(r.name.clone()).on_toggle(move |_| Msg::BotRole(id.clone())).size(16).text_size(FS_SM).style(style::checkbox::default));
    }
    let mut col = column![text("Bots").size(FS_UI).font(fonts::SEMIBOLD).style(style::text::strong), card(list)].spacing(S3);
    if can {
        col = col.push(
            column![
                row![input("Bot name", &p.bot_name, Msg::BotName).width(Length::Fill), btn("Add Bot", Some(Msg::AddBot), style::button::primary)].spacing(S2),
                roles,
            ]
            .spacing(S2),
        );
    }
    col.into()
}

fn invite_list<'a>(state: &'a State, kit: &'a Kit, expiry: usize) -> El<'a> {
    let now = super::now_ms();
    let mut picks = row![].spacing(S1);
    for (i, (name, _)) in rules::INVITE_EXPIRY.iter().enumerate() {
        picks = picks.push(button(text(*name).size(FS_SM)).on_press(Msg::InviteExpiry(i)).padding([S1, S3]).style(style::button::tab(i == expiry)));
    }
    let make = column![
        label("EXPIRE AFTER"),
        picks,
        row![btn("Create Invite", Some(Msg::NewInvite { full: false }), style::button::primary), btn("Copy Full Link", Some(Msg::NewInvite { full: true }), style::button::secondary)].spacing(S2),
        muted("A new link is copied. The full link also works while no member is online."),
    ]
    .spacing(S2);
    let list: El<'a> = match state.invites_data() {
        None => loading(),
        Some([]) => muted("No invites yet."),
        Some(invites) => {
            let mut c = Column::new().spacing(S1);
            let mut sorted: Vec<&InviteView> = invites.iter().collect();
            sorted.sort_by_key(|i| std::cmp::Reverse(i.created_ms));
            for i in sorted {
                let revoked = state.is_revoked(i);
                let live = !revoked && i.expires_ms.is_none_or(|e| e > now);
                c = c.push(
                    row![
                        column![
                            text(i.id.chars().take(8).collect::<String>()).size(FS_UI).font(fonts::MEDIUM).style(style::text::strong),
                            text(rules::invite_state(revoked, i.expires_ms, i.uses, now)).size(FS_CAPTION).style(if live { style::text::muted } else { style::text::danger }),
                        ]
                        .width(Length::Fill),
                        icon_btn(kit, Icon::Copy, "Copy", live.then(|| Msg::Copy(i.link.clone()))),
                        icon_btn(kit, Icon::Trash2, "Revoke", live.then(|| Msg::Revoke(i.id.clone()))),
                    ]
                    .spacing(S2)
                    .align_y(Alignment::Center),
                );
            }
            card(c)
        }
    };
    column![make, list].spacing(S4).into()
}

fn invites<'a>(state: &'a State, kit: &'a Kit, expiry: usize) -> El<'a> {
    invite_list(state, kit, expiry)
}

fn channel_page<'a>(state: &'a State, kit: &'a Kit, p: &'a ChannelPage) -> El<'a> {
    let v = state.view_data();
    let ch = v.and_then(|v| channel_of(v, &p.channel));
    let head = ch.map_or_else(String::new, |c| if c.voice { c.name.to_uppercase() } else { format!("# {}", c.name.to_uppercase()) });
    let mut nav = Column::new().push(nav_head(head));
    for s in ChannelSection::ALL {
        if s == ChannelSection::Permissions && ch.is_some_and(|c| c.voice) {
            continue;
        }
        nav = nav.push(nav_item(s.label(), p.section == s, Msg::ChannelSection(s)));
    }
    nav = nav.push(Space::new().height(S4)).push(
        button(text("Delete Channel").size(FS_UI).font(fonts::MEDIUM).style(style::text::danger))
            .on_press(Msg::AskDeleteChannel)
            .width(Length::Fill)
            .padding([6.0, S3])
            .style(style::button::row(false)),
    );
    let body = match (ch, &p.form) {
        (Some(ch), Some(f)) => match p.section {
            ChannelSection::Overview => overview(ch, f),
            ChannelSection::Permissions => permissions(state, p),
            ChannelSection::Invites => invite_list(state, kit, p.invite_expiry),
        },
        _ => loading(),
    };
    let dirty = p.form.as_ref().is_some_and(|f| f.dirty());
    let bar = if dirty {
        Some(unsaved_bar(0, false, Msg::ChReset, Msg::ChSave))
    } else if p.access.as_ref().is_some_and(|a| a.dirty()) {
        Some(unsaved_bar(0, false, Msg::AccessReset, Msg::AccessSave))
    } else {
        None
    };
    shell(kit, nav, column![title(p.section.label()), body].spacing(S6).padding(iced::Padding { bottom: S8, ..iced::Padding::ZERO }).into(), bar)
}

#[derive(Clone, PartialEq, Eq)]
struct Slow(u32);

impl std::fmt::Display for Slow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&rules::slowmode_label(self.0))
    }
}

fn overview<'a>(ch: &'a ChannelInfo, f: &'a super::forms::Follow<super::forms::Channel>) -> El<'a> {
    let d = &f.draft;
    let mut col = column![field("CHANNEL NAME", input("channel-name", &d.name, Msg::ChName).id("channel-name"))].spacing(S6);
    if !d.voice {
        let options: Vec<Slow> = rules::SLOWMODE.iter().map(|(_, s)| Slow(*s)).collect();
        col = col.push(field(
            "SLOWMODE",
            column![
                pick_list(options, Some(Slow(d.slowmode_s)), |s: Slow| Msg::Slowmode(s.0)).text_size(FS_UI).padding([S2, S3]),
                muted("Members can send one message per this interval. Admins and holders of Bypass slowmode are exempt."),
            ]
            .spacing(S1),
        ));
        let mut vis = Column::new().spacing(S2);
        for (value, name, help) in rules::VISIBILITY {
            vis = vis.push(
                column![
                    radio(name, value, Some(d.visibility.as_str()).filter(|v| *v == value).map(|_| value), Msg::Visibility).size(16).text_size(FS_UI).style(style::radio::default),
                    container(text(help).size(FS_CAPTION).style(style::text::faint)).padding(iced::Padding { left: S6, ..iced::Padding::ZERO }),
                ]
                .spacing(2),
            );
        }
        col = col.push(field("CONTENT", vis));
    } else {
        let cap = rules::DEFAULT_VOICE_CAP.max(ch.bitrate_kbps).max(d.bitrate_kbps);
        col = col
            .push(field(
                "BITRATE",
                column![
                    slider(rules::MIN_BITRATE..=cap, d.bitrate_kbps.clamp(rules::MIN_BITRATE, cap), Msg::Bitrate).style(style::slider::default),
                    muted(format!("{} kbps", d.bitrate_kbps)),
                ]
                .spacing(S1),
            ))
            .push(field(
                "USER LIMIT",
                column![slider(0..=rules::MAX_USER_LIMIT, d.user_limit, Msg::UserLimit).style(style::slider::default), muted(rules::user_limit_label(d.user_limit))].spacing(S1),
            ))
            .push(field(
                "RELAY",
                column![input("Automatic", &d.relay, Msg::Relay), muted("An https relay URL for this channel's calls, or empty to let each member choose.")].spacing(S1),
            ));
    }
    col.into()
}

fn access_picker<'a>(state: &'a State, a: &'a Access, on_role: fn(String) -> Msg, on_member: fn(String) -> Msg, enabled: bool) -> El<'a> {
    let mut roles = Column::new().spacing(S2);
    for (role, name) in ACCESS_ROLES {
        let fixed = moderation::access_role_fixed(role);
        roles = roles.push(
            checkbox(a.has_role(role))
                .label(name)
                .on_toggle_maybe((enabled && !fixed).then_some(move |_| on_role(role.to_string())))
                .size(16)
                .text_size(FS_UI)
                .style(style::checkbox::default),
        );
    }
    let mut members = Column::new().spacing(S2);
    if let Some(v) = state.view_data() {
        for m in v.members.iter().filter(|m| !m.banned && m.role != "owner" && m.role != "admin") {
            let id = m.root_id.clone();
            members = members.push(
                checkbox(a.members.contains(&m.root_id))
                    .label(m.display_name.clone())
                    .on_toggle_maybe(enabled.then_some(move |_| on_member(id.clone())))
                    .size(16)
                    .text_size(FS_UI)
                    .style(style::checkbox::default),
            );
        }
    }
    column![field("ROLES", roles), field("MEMBERS", scrollable(members).height(Length::Shrink).style(style::scroll::default))].spacing(S4).into()
}

fn permissions<'a>(state: &'a State, p: &'a ChannelPage) -> El<'a> {
    if let Some(e) = &p.access_error {
        return text(e.clone()).size(FS_SM).style(style::text::danger).into();
    }
    let Some(a) = &p.access else { return loading() };
    let d = &a.draft;
    let mut col = column![card(
        row![
            column![
                text("Private Channel").size(FS_UI).font(fonts::SEMIBOLD).style(style::text::strong),
                muted("Only the roles and members picked here, and the owner and admins, can see and read it."),
            ]
            .spacing(S1)
            .width(Length::Fill),
            toggler(d.private).on_toggle(Msg::AccessPrivate).size(20.0).style(style::toggle::default),
        ]
        .spacing(S4)
        .align_y(Alignment::Center),
    )]
    .spacing(S4);
    if d.private {
        col = col.push(access_picker(state, d, Msg::AccessRole, Msg::AccessMember, true));
    }
    col.into()
}

// ---- dialogs ----

pub fn layers<'a>(state: &'a State, _cx: &Cx<'a>, kit: &'a Kit) -> Vec<Layer<'a, Msg>> {
    let mut out: Vec<Layer<'a, Msg>> = state.dialogs().iter().map(|d| Layer::new(dialog_view(state, kit, d), Some(Msg::DismissDialog))).collect();
    if let Some(c) = state.confirm() {
        out.push(c.layer(Msg::Confirmed, Msg::CancelConfirm));
    }
    out
}

fn dialog_view<'a>(state: &'a State, kit: &'a Kit, d: &'a Dialog) -> El<'a> {
    match d {
        Dialog::Servers(s) => {
            let join = s.tab == Some(Tab::Join);
            // The tab list (`server-dialog.tsx`): 40 px tabs, 16 px medium, an accent underline under the open one, and
            // a 1 px line under them all. The underline is as wide as the label (Iced cannot size it to the text).
            let tab = |label: &'static str, t: Tab, on: bool, w: f32| -> El<'a> {
                let underline = container(Space::new()).width(w).height(2).style(move |th: &iced::Theme| container::Style {
                    background: on.then(|| Background::Color(Palette::of(th).accent_text)),
                    ..Default::default()
                });
                let label = text(label).size(16).line_height(lh(22.0)).font(fonts::MEDIUM).style(move |th: &iced::Theme| text::Style {
                    color: Some(if on { Palette::of(th).text_strong } else { Palette::of(th).muted }),
                });
                button(column![container(label).height(38).center_y(38), underline]).on_press(Msg::Tab(t)).padding(0).style(|_, _| button::Style::default()).into()
            };
            let tabs = column![
                row![tab("Create server", Tab::Create, !join, 101.0), tab("Join server", Tab::Join, join, 81.0)].spacing(S4),
                container(Space::new()).width(Length::Fill).height(1).style(|th: &iced::Theme| container::Style {
                    background: Some(Background::Color(Palette::of(th).border)),
                    ..Default::default()
                }),
            ];
            let d = dialog("Servers").close(&kit.icons, Msg::DismissDialog).push(tabs);
            if join {
                d.push(sm_muted("Paste an invite link from someone in the server."))
                    .push(text_box(&s.invite_box, "dissent://invite/…", Msg::InviteEdit))
                    .action(modal::btn(if s.busy { "Joining…" } else { "Join server" }, (!s.busy).then_some(Msg::DoJoin), B::Primary))
                    .into()
            } else {
                // A 96 px round tile with a 28 px accent "+" badge on its corner. The web UI's edge is dashed; Iced
                // draws solid borders only.
                let inner: El<'a> = match &s.icon {
                    Some(p) => image(p.preview.clone()).width(92).height(92).content_fit(iced::ContentFit::Cover).border_radius(46.0).into(),
                    None => kit.icons.themed(Icon::Camera, 32.0, |p| p.muted).into(),
                };
                let tile = container(inner).center(96).style(|th: &iced::Theme| {
                    let p = Palette::of(th);
                    container::Style { background: Some(Background::Color(p.elevated)), border: border::rounded(48).width(2).color(p.border_strong), ..Default::default() }
                });
                let badge = container(kit.icons.themed(Icon::Plus, 16.0, |p| p.on_accent)).center(28).style(|th: &iced::Theme| {
                    let p = Palette::of(th);
                    container::Style { background: Some(Background::Color(p.accent)), border: border::rounded(14).width(2).color(p.chat), ..Default::default() }
                });
                let picker = button(stack![tile, container(badge).width(96).height(96).align_right(96).align_bottom(96)])
                    .on_press(Msg::Pick(PickFor::NewServerIcon))
                    .padding(0)
                    .style(|_, _| button::Style::default());
                let form = column![
                    column![
                        text("Customize Your Server").size(FS_HEAD).line_height(lh(24.0)).font(fonts::BOLD).style(style::text::strong),
                        sm_muted("Give your new server a personality with a name and an icon. You can always change it later."),
                    ]
                    .spacing(S1),
                    container(picker).center_x(Length::Fill),
                    column![
                        row![
                            text("SERVER NAME").size(FS_META).font(fonts::SEMIBOLD).style(style::text::muted),
                            text("*").size(FS_META).font(fonts::SEMIBOLD).style(|th: &iced::Theme| text::Style { color: Some(Palette::of(th).danger_text) }),
                        ]
                        .spacing(S1),
                        modal::input("Server name", &s.name).on_input(Msg::ServerName).on_submit(Msg::DoCreateServer).id("create-server-name"),
                    ]
                    .spacing(S2),
                ]
                .spacing(S4);
                d.push(form)
                    .action(modal::btn("Back", Some(Msg::Tab(Tab::Join)), B::Secondary))
                    .action(modal::btn(if s.busy { "Creating…" } else { "Create" }, (!s.busy && !s.name.trim().is_empty()).then_some(Msg::DoCreateServer), B::Primary))
                    .into()
            }
        }
        Dialog::Join { preview, busy, .. } => {
            let dlg = dialog("Join Server").close(&kit.icons, Msg::DismissDialog);
            match preview {
                None => dlg.push(muted("Looking up the invite…")).into(),
                Some(Err(e)) => dlg.push(text(format!("This invite could not be read: {e}")).size(FS_SM).style(style::text::danger)).action(modal::btn("Close", Some(Msg::DismissDialog), B::Secondary)).into(),
                Some(Ok(p)) => {
                    let head = row![
                        Avatar::new(&p.community, &p.name).picture(picture(state, ImageKind::Avatar, p.icon.as_deref())).size(AvatarSize::Lg),
                        column![
                            text(p.name.clone()).size(FS_TITLE).font(fonts::BOLD).style(style::text::strong),
                            muted(format!("{} online · {} members", p.online_count, p.member_count)),
                        ]
                        .spacing(S1)
                    ]
                    .spacing(S4)
                    .align_y(Alignment::Center);
                    let mut dlg = dlg.push(head);
                    if !p.description.is_empty() {
                        dlg = dlg.push(text(p.description.clone()).size(FS_SM).style(style::text::body));
                    }
                    let dead = match p.invite {
                        InviteStatus::Revoked => Some("This invite was revoked."),
                        InviteStatus::Expired => Some("This invite has expired."),
                        _ => None,
                    };
                    if p.already_member {
                        dlg.push(muted("You are already a member."))
                            .action(modal::btn("Open Server", Some(Msg::OpenJoined(p.community.clone())), B::Primary))
                            .into()
                    } else if let Some(dead) = dead {
                        dlg.push(text(dead).size(FS_SM).style(style::text::danger)).action(modal::btn("Close", Some(Msg::DismissDialog), B::Secondary)).into()
                    } else {
                        dlg.action(modal::btn("Cancel", Some(Msg::DismissDialog), B::Secondary))
                            .action(modal::btn(if *busy { "Joining…" } else { "Join Server" }, (!*busy).then_some(Msg::DoJoin), B::Primary))
                            .into()
                    }
                }
            }
        }
        Dialog::CreateChannel { place, form, busy, .. } => {
            // `create-channel-dialog.tsx`: a 480 px panel frame, the type as two bordered rows, the name with the
            // type's icon inside the field, the Private Channel switch, and two buttons sharing the footer.
            let kind_row = |voice: bool, icon: Icon, title: &'static str, desc: &'static str| -> El<'a> {
                let on = form.voice == voice;
                let dot = container(if on {
                    Element::from(container(Space::new()).width(8).height(8).style(|th: &iced::Theme| container::Style {
                        background: Some(Background::Color(Palette::of(th).text_strong)),
                        border: border::rounded(4),
                        ..Default::default()
                    }))
                } else {
                    Space::new().into()
                })
                .center(20)
                .style(move |th: &iced::Theme| {
                    let p = Palette::of(th);
                    container::Style {
                        background: on.then_some(Background::Color(p.accent)),
                        border: border::rounded(10).width(2).color(if on { p.accent } else { p.faint }),
                        ..Default::default()
                    }
                });
                let head = row![
                    kit.icons.themed(icon, 20.0, |p| p.text_strong),
                    text(title).size(FS_BODY).line_height(lh(19.0)).font(fonts::SEMIBOLD).style(style::text::strong)
                ]
                .spacing(S2)
                .align_y(Alignment::Center);
                let body = column![head, text(desc).size(FS_SM).line_height(lh(17.0)).style(style::text::muted)].spacing(S1);
                button(row![container(dot).padding(Padding { top: 2.0, ..Padding::ZERO }), body].spacing(S3))
                    .on_press(Msg::NewChVoice(voice))
                    .padding(S3)
                    .width(Length::Fill)
                    .style(|th: &iced::Theme, st| {
                        let p = Palette::of(th);
                        button::Style {
                            background: matches!(st, button::Status::Hovered | button::Status::Pressed).then_some(Background::Color(p.elevated)),
                            border: border::rounded(8).width(1).color(p.border),
                            text_color: p.text,
                            ..Default::default()
                        }
                    })
                    .into()
            };
            let heading = |t: &'static str| text(t).size(FS_SM).line_height(lh(19.0)).font(fonts::SEMIBOLD).style(style::text::strong);
            let kinds = column![
                heading("Channel Type"),
                column![
                    kind_row(false, Icon::Hash, "Text", "Send messages, images, GIFs, emoji, opinions, and puns"),
                    kind_row(true, Icon::Volume2, "Voice", "Hang out together with voice"),
                ]
                .spacing(S2),
            ]
            .spacing(S2);
            let name_field = stack![
                modal::input("new-channel", &form.name)
                    .on_input(Msg::NewChName)
                    .on_submit(Msg::DoCreateChannel)
                    .id("new-channel-name")
                    .padding(Padding { top: 10.0, right: S3, bottom: 10.0, left: 36.0 }),
                container(kit.icons.themed(if form.voice { Icon::Volume2 } else { Icon::Hash }, 16.0, |p| p.muted)).padding(Padding { left: S3, ..Padding::ZERO }).center_y(40),
            ];
            let private = form.private && !form.voice;
            let mut private_section = column![
                row![
                    row![
                        kit.icons.themed(Icon::Lock, 20.0, |p| p.text_strong),
                        text("Private Channel").size(FS_BODY).line_height(lh(19.0)).font(fonts::SEMIBOLD).style(style::text::strong)
                    ]
                    .spacing(S2)
                    .align_y(Alignment::Center),
                    Space::new().width(Length::Fill),
                    toggler(private).on_toggle_maybe((!form.voice).then_some(Msg::NewChPrivate)).size(20.0).style(style::toggle::default),
                ]
                .spacing(S3)
                .align_y(Alignment::Center),
                text("Only selected members and roles will be able to view this channel.").size(FS_SM).line_height(lh(17.0)).style(style::text::muted),
            ]
            .spacing(S1);
            if private {
                private_section = private_section.push(container(access_picker(state, &form.access, Msg::NewChRole, Msg::NewChMember, true)).padding(Padding { top: S2, ..Padding::ZERO }));
            }
            dialog("Create Channel")
                .description(place.as_str())
                .close(&kit.icons, Msg::DismissDialog)
                .panel()
                .push(kinds)
                .push(column![heading("Channel Name"), name_field].spacing(S2))
                .push(private_section)
                .action(wide_btn("Cancel", Some(Msg::DismissDialog), B::Secondary))
                .action(wide_btn(if *busy { "Creating…" } else { "Create Channel" }, (!*busy && form.ready().is_some()).then_some(Msg::DoCreateChannel), B::Primary))
                .into()
        }
        Dialog::Category { category, name, .. } => {
            let editing = category.is_some();
            dialog(if editing { "Rename Category" } else { "Create Category" })
                .close(&kit.icons, Msg::DismissDialog)
                .push(modal::input("New category", name).on_input(Msg::CategoryName).on_submit(Msg::DoCategory).id("category-name"))
                .action(modal::btn("Cancel", Some(Msg::DismissDialog), B::Secondary))
                .action(modal::btn(if editing { "Save" } else { "Create Category" }, (!name.trim().is_empty()).then_some(Msg::DoCategory), B::Primary))
                .into()
        }
        Dialog::Invite { link, .. } => {
            // `invite-dialogs.tsx` through `link-dialog.tsx`: the link read-only in mono with Copy beside it, and the
            // full-link button under it. No footer.
            let (value, placeholder, copy) = match link {
                None => ("", "Creating link…", None),
                Some(Err(_)) => ("", "Could not create link", None),
                Some(Ok(l)) => (l.as_str(), "", Some(Msg::Copy(l.clone()))),
            };
            let field = modal::input(placeholder, value).font(iced::Font::MONOSPACE).size(FS_META).width(Length::Fill).style(|t, st| {
                // Read-only, not disabled: the link reads at full strength (`<Input readOnly>`).
                style::input::default(t, if st == text_input::Status::Disabled { text_input::Status::Active } else { st })
            });
            let mut d = dialog("Invite people")
                .close(&kit.icons, Msg::DismissDialog)
                .push(sm_muted("Anyone with this link can join the server. Share it out of band."))
                .push(row![field, modal::btn_icon(&kit.icons, Icon::Copy, "Copy", copy, B::Primary)].spacing(S2).align_y(Alignment::Center));
            if let Some(Err(e)) = link {
                d = d.push(text(e.clone()).size(FS_SM).style(style::text::danger));
            }
            d = d.push(modal::btn("Copy full link (older versions)", Some(Msg::NewInvite { full: true }), B::Outline));
            d.into()
        }
        Dialog::Token(token) => dialog("Bot Token")
            .description("Copy the token now. It is shown only once; anyone with it can act as the bot.")
            .push(container(text(token.as_str()).size(FS_SM).font(iced::Font::MONOSPACE)).padding(S3).width(Length::Fill).style(style::container::card))
            .action(modal::btn("Copy", Some(Msg::Copy(token.clone())), B::Secondary))
            .action(modal::btn("Done", Some(Msg::DismissDialog), B::Primary))
            .into(),
    }
}

fn lh(px: f32) -> iced::widget::text::LineHeight {
    iced::widget::text::LineHeight::Absolute(px.into())
}

fn sm_muted<'a>(t: impl text::IntoFragment<'a>) -> El<'a> {
    text(t).size(FS_SM).line_height(lh(19.0)).style(style::text::muted).into()
}

/// A three-row text box (`components/ui/textarea.tsx`, `rows={3}`): 16/22 text, 10 px by 12 px padding, 88 px high.
fn text_box<'a>(content: &'a text_editor::Content, placeholder: &'a str, on: fn(text_editor::Action) -> Msg) -> El<'a> {
    text_editor(content)
        .placeholder(placeholder)
        .on_action(on)
        .size(FS_BODY)
        .line_height(lh(22.0))
        .padding([10.0, 12.0])
        .height(88)
        .style(style::input::editor)
        .into()
}

/// A dialog button that takes its share of a footer row (Create Channel's two-column footer).
fn wide_btn<'a>(label: &'a str, msg: Option<Msg>, kind: B) -> El<'a> {
    let font = if matches!(kind, B::Outline | B::Ghost) { fonts::MEDIUM } else { fonts::SEMIBOLD };
    button(container(text(label).size(FS_SM).line_height(lh(18.0)).font(font)).center_x(Length::Fill))
        .on_press_maybe(msg)
        .padding([11.0, 20.0])
        .width(Length::Fill)
        .style(move |t, s| style::button::style(Palette::of(t), kind, s))
        .into()
}

/// Screenshots of the area's dialogs for comparing with the web UI, in `target/ui-shots/dialogs/`:
/// `cargo test -p dissent-desktop-iced --lib server::view::shots -- --ignored`.
#[cfg(test)]
mod shots {
    use super::super::forms::NewChannel;
    use super::super::{Dialog, Servers, State, Tab};
    use super::dialog_view;
    use crate::ui::{modal, Kit, Layer, Mode};

    fn shot(state: &State, kit: &Kit, d: &Dialog, name: &str) {
        let settings = iced_test::core::Settings {
            fonts: crate::ui::fonts::ALL.iter().map(|f| std::borrow::Cow::Borrowed(*f)).collect(),
            default_font: crate::ui::fonts::SANS,
            ..Default::default()
        };
        let base = iced::widget::container(iced::widget::Space::new())
            .width(iced::Length::Fill)
            .height(iced::Length::Fill)
            .style(|t: &iced::Theme| iced::widget::container::Style { background: Some(crate::ui::Palette::of(t).chat.into()), ..Default::default() });
        let layer = Layer::new(dialog_view(state, kit, d), None);
        let mut ui = iced_test::Simulator::with_size(settings, (1600.0, 900.0), modal::host(base, vec![layer]));
        let snap = ui.snapshot(&crate::ui::palette::theme(Mode::Dark)).expect("snapshot");
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/ui-shots/dialogs");
        std::fs::create_dir_all(&dir).expect("shot dir");
        let _ = std::fs::remove_file(dir.join(format!("iced-{name}-wgpu.png")));
        snap.matches_image(dir.join(format!("iced-{name}.png"))).expect("write the snapshot");
    }

    #[test]
    #[ignore = "writes screenshots"]
    fn server_dialogs() {
        let kit = Kit::new(Mode::Dark);
        let state = State::default();
        let servers = |tab| Dialog::Servers(Servers { tab: Some(tab), name: "Sami's server".into(), ..Default::default() });
        shot(&state, &kit, &servers(Tab::Create), "servers");
        shot(&state, &kit, &servers(Tab::Join), "servers-join");
        let link = "dissent://invite/mock-c1-95".to_string();
        let qr = crate::ui::qr::Qr::default();
        shot(&state, &kit, &Dialog::Invite { community: "c1".into(), link: Some(Ok(link)), qr }, "invite-people");
        let place = "in Book Club".to_string();
        shot(&state, &kit, &Dialog::CreateChannel { community: "c1".into(), category: None, place, form: NewChannel::default(), busy: false }, "create-channel");
        shot(&state, &kit, &Dialog::Category { community: "c1".into(), category: None, name: String::new() }, "create-category");
    }
}
