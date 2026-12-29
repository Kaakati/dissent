//! The Settings window (`settings/settings-page.tsx`): the searchable section list on the left, the open page under
//! its title (at most 740 px wide), the close button with its ESC label, and the dialogs over them.

use dissent_app::voice_settings::{EchoEngineChoice, NoiseMode, Profile, MAX_VOLUME};
use dissent_ui_model::disclaimer::{self, Block};
use dissent_ui_model::format::{self, OLDER_VERSIONS_NOTE, RELEASED_LIMIT};
use dissent_ui_model::settings::{self as rules, IpChoice, METER_BARS, SCALE_MAX, SCALE_MIN};
use dissent_ui_model::ui_prefs::{Density, Look, NotifyContent, UiPrefs, FONT_SCALES, VOLUME_STEP};
use iced::widget::{button, column, container, row, slider, text, Column, Row, Space};
use iced::{Alignment, Background, Element, Length};

use super::parts::{self, btn, check, field, heading, hint, line, list, list_row, radio_row, radio_with, select, Kind};
use super::{account, devices, network, pages, privacy, voice, Msg, Page, Select, ShellEdit, State};
use crate::areas::Cx;
use crate::ui::icons::{Icon, Icons};
use crate::ui::modal::{self, Layer};
use crate::ui::tokens::{FS_BODY, FS_HEAD, FS_META, FS_SM, FS_UI, ICON, ICON_SM, S1, S2, S3, S4, S6, S8};
use crate::ui::{fonts, style, Avatar, AvatarSize, Kit, Palette};

/// The page column's widest.
pub const PAGE_MAX_W: f32 = 740.0;
/// The section list's width.
pub const NAV_W: f32 = 218.0;

/// The disclaimer shipped with the app, shown read-only from About.
pub const DISCLAIMER: &str = include_str!("../../../../../DISCLAIMER.md");

type E<'a> = Element<'a, Msg>;

pub fn view<'a>(s: &'a State, cx: &Cx<'a>, kit: &'a Kit) -> E<'a> {
    let icons = &kit.icons;
    let Some(page) = s.page() else { return Space::new().into() };
    let base = row![nav(s, page, icons), content(s, page, cx, icons), close(icons)].height(Length::Fill);
    let base = container(base).width(Length::Fill).height(Length::Fill).style(|t: &iced::Theme| {
        let p = Palette::of(t);
        container::Style { background: Some(Background::Color(p.chat)), text_color: Some(p.text), ..Default::default() }
    });
    let mut layers: Vec<Layer<'a, Msg>> = Vec::new();
    if s.disclaimer_open() {
        layers.push(disclaimer_layer(icons));
    }
    if let Some(c) = s.confirm() {
        layers.push(c.layer(Msg::Confirmed, Msg::Dismiss));
    }
    modal::host(base, layers)
}

fn nav<'a>(s: &'a State, page: Page, icons: &Icons) -> E<'a> {
    let search = field("Search", s.query(), Some(Msg::Search), None);
    let mut col = Column::new().spacing(2).push(search).push(Space::new().height(S2));
    let found = super::matching(s.query());
    if found.is_empty() {
        col = col.push(container(text("No matching settings").size(FS_SM).style(style::text::muted)).padding([S2, S2]));
    }
    for p in found {
        let on = p == page;
        let label = row![icons.themed(p.icon(), ICON_SM, move |c| if on { c.text_strong } else { c.muted }), text(p.label()).size(FS_UI)]
            .spacing(S2)
            .align_y(Alignment::Center);
        col = col.push(button(label).padding([6.0, S2]).width(Length::Fill).style(style::button::row(on)).on_press(Msg::Nav(p)));
    }
    container(crate::ui::scroll(col.padding([S6, S2])))
        .width(NAV_W)
        .height(Length::Fill)
        .style(|t: &iced::Theme| container::Style { background: Some(Background::Color(Palette::of(t).sidebar)), ..Default::default() })
        .into()
}

fn close<'a>(icons: &Icons) -> E<'a> {
    let x = button(icons.themed(Icon::X, ICON, |p| p.muted)).padding(8).style(style::button::outline).on_press(Msg::Close);
    container(column![x, text("ESC").size(FS_META).font(fonts::SEMIBOLD).style(style::text::muted)].spacing(S1).align_x(Alignment::Center))
        .padding([S8, S4])
        .into()
}

fn content<'a>(s: &'a State, page: Page, cx: &Cx<'a>, icons: &'a Icons) -> E<'a> {
    let title = text(page.label()).size(FS_HEAD).font(fonts::SEMIBOLD).style(style::text::strong);
    let body = page_view(s, page, cx, icons);
    let col = column![title, body].spacing(S6).max_width(PAGE_MAX_W).padding([S8, S8]);
    container(crate::ui::scroll(container(col).width(Length::Fill).center_x(Length::Fill)))
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

fn page_view<'a>(s: &'a State, page: Page, cx: &Cx<'a>, icons: &'a Icons) -> E<'a> {
    match page {
        Page::Account => account_page(s, cx, icons),
        Page::Recovery => recovery_page(&s.recovery, icons),
        Page::Devices => devices_page(&s.devices, cx, icons),
        Page::Privacy => privacy_page(s),
        Page::Inbox => inbox_page(&s.inbox, icons),
        Page::Appearance => appearance_page(s),
        Page::Notifications => sounds_page(s),
        Page::Voice => voice_page(s, cx, icons),
        Page::Keybinds => keybinds_page(s, icons),
        Page::Downloads => downloads_page(s, icons),
        Page::Network => network_page(s, cx, icons),
        Page::Updates => updates_page(&s.updates, icons),
        Page::About => about_page(&s.updates, icons),
    }
}

fn loading<'a>() -> E<'a> {
    hint("Loading…")
}

/// What a page shows when the window runs without the desktop services (the engine alone, in tests).
fn needs_app<'a>() -> E<'a> {
    hint("These settings are kept by the desktop app.")
}

fn shell_check<'a>(s: &'a State, label: &'a str, get: fn(&dissent_app::shell_settings::ShellView) -> bool, edit: fn(bool) -> ShellEdit) -> E<'a> {
    match s.shell() {
        Some(v) => check(label, get(v), true, move |on| Msg::Shell(edit(on))),
        None => check(label, false, false, |_| Msg::Dismiss),
    }
}

// ---- my identity ----

fn account_page<'a>(s: &'a State, cx: &Cx<'a>, icons: &'a Icons) -> E<'a> {
    let a = &s.account;
    let am = |msg: account::Msg| Msg::Account(msg);
    let Some(me) = a.me.value() else { return loading() };
    let busy = a.busy;
    let mut blocks: Vec<(Option<&'a str>, Vec<E<'a>>)> = Vec::new();

    let mut avatar_buttons = vec![btn(icons, Some(Icon::Image), "Change avatar", Kind::Outline, (!busy).then(|| am(account::Msg::PickAvatar)))];
    if me.avatar.is_some() {
        avatar_buttons.push(btn(icons, Some(Icon::Trash2), "Remove avatar", Kind::Secondary, (!busy).then(|| Msg::Ask(super::Ask::ClearAvatar))));
    }
    let avatar = Avatar::new(&me.root_id, &me.display_name).picture(a.avatar.as_ref()).size(AvatarSize::Xl);
    blocks.push((Some("Avatar"), vec![row![avatar, line(avatar_buttons)].spacing(S4).align_y(Alignment::Center).into()]));

    let mut deco = vec![btn(icons, Some(Icon::Upload), "Upload decoration", Kind::Outline, (!busy).then(|| am(account::Msg::PickDecoration)))];
    if me.decoration.is_some() {
        deco.push(btn(icons, None, "Remove decoration", Kind::Secondary, (!busy).then(|| am(account::Msg::ClearDecoration))));
    }
    let mut deco_rows = vec![line(deco), hint("An animated frame around your avatar: a PNG, GIF or WebP of up to 2 MB.")];
    if !a.recents.is_empty() {
        let recents = a
            .recents
            .iter()
            .enumerate()
            .map(|(i, r)| btn(icons, None, format!("Recent {}", i + 1), Kind::Ghost, (!busy).then(|| am(account::Msg::UseRecent(r.id.clone())))))
            .collect();
        deco_rows.push(line(recents));
    }
    blocks.push((Some("Avatar decoration"), deco_rows));

    let mut banner_rows: Vec<E<'a>> = Vec::new();
    if let Some(h) = a.banner.as_ref() {
        banner_rows.push(iced::widget::image(h.clone()).width(320).height(180).content_fit(iced::ContentFit::Cover).into());
    }
    let presets: Vec<E<'a>> = dissent_ui_model::server::BANNER_PRESETS
        .iter()
        .enumerate()
        .map(|(i, (name, top, bottom))| preset_swatch(name, *top, *bottom, me.banner_preset == Some(i as u8), (!busy).then(|| am(account::Msg::BannerPreset(i as u8)))))
        .collect();
    banner_rows.push(Row::with_children(presets).spacing(S2).wrap().into());
    let mut banner_buttons = vec![btn(icons, Some(Icon::Upload), "Upload", Kind::Outline, (!busy).then(|| am(account::Msg::PickBanner)))];
    if me.banner.is_some() || me.banner_preset.is_some() {
        banner_buttons.push(btn(icons, Some(Icon::Trash2), "Remove", Kind::Secondary, (!busy).then(|| am(account::Msg::ClearBanner))));
    }
    banner_rows.push(line(banner_buttons));
    banner_rows.push(hint("Shown behind your profile card, in DMs and on your full profile. A 16:9 picture of up to 512 KB, a looping GIF of up to 2 MB, or a colour."));
    blocks.push((Some("Banner"), banner_rows));

    let saved = me.theme.as_ref().map(|t| (t.primary, t.accent));
    let draft = &a.theme;
    let swatch = |hex: &str| colour_swatch(dissent_ui_model::profile_theme::from_hex(hex));
    let theme_rows = vec![
        line(vec![
            text("Primary").size(FS_SM).style(style::text::muted).into(),
            swatch(&draft.0),
            container(field("#rrggbb", &draft.0, Some(|v| Msg::Account(account::Msg::ThemePrimary(v))), None)).width(120).into(),
            text("Accent").size(FS_SM).style(style::text::muted).into(),
            swatch(&draft.1),
            container(field("#rrggbb", &draft.1, Some(|v| Msg::Account(account::Msg::ThemeAccent(v))), None)).width(120).into(),
        ]),
        hint("Everyone sees these on your profile. Bright colours are darkened so your name stays readable."),
        line({
            let can = account::theme_changed(draft, saved) && account::theme_of(draft).is_some() && !busy;
            let mut b = vec![btn(icons, None, "Save theme", Kind::Primary, can.then(|| am(account::Msg::SaveTheme)))];
            if saved.is_some() {
                b.push(btn(icons, None, "Reset", Kind::Secondary, (!busy).then(|| am(account::Msg::ResetTheme))));
            }
            b
        }),
    ];
    blocks.push((Some("Profile theme"), theme_rows));

    blocks.push((
        Some("Display name"),
        vec![line(vec![
            field("Display name", &a.name, Some(|v| Msg::Account(account::Msg::Name(v))), Some(am(account::Msg::SaveName))),
            btn(icons, None, "Save", Kind::Primary, (!busy).then(|| am(account::Msg::SaveName))),
        ])],
    ));

    let user = account::user_address(&me.root_id);
    let device = account::device_address(&me.device_id);
    let mut identity = vec![address_row(icons, "User address", user)];
    // The user address's QR code, to scan and verify (`<AddressCard kind="user" label="User address" qr />`).
    if let Some(qr) = a.user_qr.view() {
        identity.push(qr);
        identity.push(hint("Scan to verify this address"));
    }
    identity.push(address_row(icons, "Device address", device));
    blocks.push((Some("Identity"), identity));

    if let Some(h) = a.handle.as_ref() {
        blocks.push((Some("Website handle"), handle_rows(a, h, icons)));
    }

    let mut phrase_rows = vec![line(vec![btn(
        icons,
        Some(Icon::KeyRound),
        if a.phrase.is_some() { "Hide recovery phrase" } else { "Show recovery phrase" },
        Kind::Outline,
        cx.services.is_some().then(|| am(account::Msg::TogglePhrase)),
    )])];
    if let Some(p) = a.phrase.as_deref() {
        phrase_rows.push(parts::warn("Anyone with these 24 words controls your identity. Keep them offline and never share them."));
        phrase_rows.push(parts::code(p));
        phrase_rows.push(line(vec![btn(icons, Some(Icon::Copy), "Copy phrase", Kind::Outline, Some(am(account::Msg::CopyPhrase)))]));
    }
    blocks.push((Some("Recovery phrase"), phrase_rows));

    blocks.push((
        Some("Import recovery phrase"),
        vec![
            hint("Restoring replaces the identity stored on this device."),
            field("24 recovery words, separated by spaces", &a.import, Some(|v| Msg::Account(account::Msg::ImportText(v))), None),
            line(vec![btn(
                icons,
                Some(Icon::KeyRound),
                "Import phrase",
                Kind::DangerOutline,
                (cx.services.is_some() && !busy && !a.import.trim().is_empty()).then(|| am(account::Msg::Import)),
            )]),
        ],
    ));
    parts::blocks(blocks)
}

fn handle_rows<'a>(a: &'a account::State, h: &'a dissent_app::website_handles::SetupView, icons: &'a Icons) -> Vec<E<'a>> {
    let am = |msg: account::Msg| Msg::Account(msg);
    match (h.domain.as_deref(), h.record_name.as_deref(), h.handle.as_deref()) {
        (Some(domain), Some(name), Some(handle)) => {
            let mut buttons = vec![btn(
                icons,
                Some(Icon::RefreshCw),
                if a.checking { "Checking…" } else { "Check now" },
                Kind::Primary,
                (!a.checking).then(|| am(account::Msg::Check)),
            )];
            if a.verified() && a.servers > 0 {
                buttons.push(btn(
                    icons,
                    Some(Icon::AtSign),
                    "Use as my handle in my servers",
                    Kind::Outline,
                    (!a.claiming).then(|| am(account::Msg::ClaimEverywhere(handle.to_string()))),
                ));
            }
            buttons.push(btn(icons, Some(Icon::Trash2), "Remove", Kind::Secondary, Some(Msg::Ask(super::Ask::RemoveHandle))));
            vec![
                row![icons.themed(Icon::AtSign, ICON_SM, |p| p.text_strong), text(handle).size(FS_BODY).font(fonts::SEMIBOLD)]
                    .spacing(S1)
                    .align_y(Alignment::Center)
                    .into(),
                hint(format!("In the DNS settings for {domain}, add this TXT record. Some DNS providers want only \"_dissent\" as the name.")),
                record_row(icons, "Type", h.record_type),
                record_row(icons, "Name", name),
                record_row(icons, "Value", &h.record_value),
                hint(account::check_line(h.check.as_ref())),
                line(buttons),
            ]
        }
        _ => vec![
            hint("If you own a website, prove a handle like @example.com. You publish one DNS record, and everyone's app checks it for itself."),
            line(vec![
                field("example.com", &a.domain, Some(|v| Msg::Account(account::Msg::Domain(v))), Some(am(account::Msg::SetDomain))),
                btn(icons, None, "Set up", Kind::Primary, (!a.domain.trim().is_empty()).then(|| am(account::Msg::SetDomain))),
            ]),
        ],
    }
}

fn record_row<'a>(icons: &Icons, label: &'static str, value: &'a str) -> E<'a> {
    row![
        container(text(label).size(FS_SM).style(style::text::muted)).width(56),
        parts::code(value),
        parts::icon_btn(icons, Icon::Copy, label, Some(Msg::Account(account::Msg::Copy { what: label, value: value.to_string() }))),
    ]
    .spacing(S2)
    .align_y(Alignment::Center)
    .into()
}

fn address_row<'a>(icons: &Icons, label: &'static str, full: String) -> E<'a> {
    let short = dissent_ui_model::people::short_address(&full);
    let shown = if short.is_empty() { "—".to_string() } else { short };
    let copy = (!full.is_empty()).then(|| Msg::Account(account::Msg::Copy { what: label, value: full.clone() }));
    row![
        container(text(label).size(FS_SM).style(style::text::muted)).width(120),
        text(shown).size(FS_SM).font(fonts::MONO).style(style::text::strong),
        parts::icon_btn(icons, Icon::Copy, label, copy),
    ]
    .spacing(S2)
    .align_y(Alignment::Center)
    .into()
}

fn rgb(c: u32) -> iced::Color {
    iced::Color::from_rgb8((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

fn preset_swatch<'a>(name: &'a str, top: u32, bottom: u32, on: bool, press: Option<Msg>) -> E<'a> {
    let fill = iced::gradient::Linear::new(std::f32::consts::PI).add_stop(0.0, rgb(top)).add_stop(1.0, rgb(bottom));
    let face = container(Space::new()).width(40).height(24).style(move |t: &iced::Theme| {
        let p = Palette::of(t);
        container::Style {
            background: Some(Background::Gradient(fill.into())),
            border: iced::Border { color: if on { p.accent } else { p.border }, width: if on { 2.0 } else { 1.0 }, radius: 6.0.into() },
            ..Default::default()
        }
    });
    crate::ui::popover::tip(button(face).padding(0).style(style::button::ghost).on_press_maybe(press), name, crate::ui::popover::TipPosition::Top)
}

fn colour_swatch<'a>(c: Option<[u8; 3]>) -> E<'a> {
    container(Space::new())
        .width(24)
        .height(24)
        .style(move |t: &iced::Theme| {
            let p = Palette::of(t);
            container::Style {
                background: c.map(|[r, g, b]| Background::Color(iced::Color::from_rgb8(r, g, b))),
                border: iced::Border { color: p.border, width: 1.0, radius: 4.0.into() },
                ..Default::default()
            }
        })
        .into()
}

// ---- recovery ----

fn recovery_page<'a>(r: &'a pages::Recovery, icons: &'a Icons) -> E<'a> {
    use pages::RecoveryMsg as R;
    let rm = Msg::Recovery;
    match &r.loaded {
        None => return loading(),
        Some(Err(e)) => return parts::error(e.as_str()),
        Some(Ok(())) => {}
    }
    let mut col = Column::new().spacing(S6);
    col = col.push(hint(
        "If you lose your recovery phrase, enough of your guardians can vouch for a new key. Your roles and handles in every server move with you. Guardians never hold a copy of your key.",
    ));
    let head = row![
        text(format!("GUARDIANS — {} OF {}", r.guardians.len(), rules::MAX_GUARDIANS)).size(FS_META).font(fonts::SEMIBOLD).style(style::text::muted).width(Length::Fill),
        btn(icons, Some(Icon::UserPlus), "Add guardian", Kind::Outline, Some(rm(R::TogglePicker))),
    ]
    .align_y(Alignment::Center);
    let mut guardians = Column::new().spacing(S3).push(head);
    match &r.picker {
        Some(Err(e)) => guardians = guardians.push(parts::error(e.as_str())),
        Some(Ok(_)) => {
            let free = r.free();
            if free.is_empty() {
                guardians = guardians.push(hint("Every contact is already a guardian."));
            } else {
                let picks: Vec<E<'a>> = free.into_iter().map(|c| btn(icons, None, c.display_name.as_str(), Kind::Outline, Some(rm(R::Pick(c.clone()))))).collect();
                guardians = guardians.push(Row::with_children(picks).spacing(S2).wrap());
            }
        }
        None => {}
    }
    if !r.guardians.is_empty() {
        let rows = r
            .guardians
            .iter()
            .map(|g| {
                list_row(
                    g.display_name.as_str(),
                    rules::shared_label(g.shared),
                    vec![parts::icon_btn(icons, Icon::X, "Remove guardian", Some(rm(R::Remove(g.root_id.clone()))))],
                )
            })
            .collect();
        guardians = guardians.push(list(rows));
    }
    col = col.push(guardians);
    let count = r.guardians.len().max(1);
    let choices: Vec<E<'a>> = (1..=count)
        .map(|n| {
            let on = n == r.threshold;
            button(text(format!("{n} of {count}")).size(FS_BODY).font(fonts::SEMIBOLD))
                .padding([10.0, S4])
                .style(style::button::tab(on))
                .on_press(rm(R::Threshold(n)))
                .into()
        })
        .collect();
    col = col.push(parts::block(
        Some("How many must agree"),
        false,
        vec![Row::with_children(choices).spacing(S2).wrap().into(), hint(rules::threshold_hint(r.threshold, r.guardians.len()))],
    ));
    col = col.push(row![icons.themed(Icon::KeyRound, ICON_SM, |p| p.muted), hint(
        "Saving signs this list with your key and shares it with your devices. To recover, open Recover account on a new device and send the link it shows to your guardians."
    )].spacing(S2));
    col = col.push(parts::block(
        Some("Help a friend recover"),
        false,
        vec![
            hint("If you are someone's guardian and they sent you a recovery link, open it here. You approve only after they read you the code on their screen."),
            line(vec![
                field("dissent://recover/…", &r.friend_link, Some(|v| Msg::Recovery(R::FriendLink(v))), Some(rm(R::OpenFriendLink))),
                btn(icons, None, "Open", Kind::Outline, (!r.friend_link.trim().is_empty()).then(|| rm(R::OpenFriendLink))),
            ]),
        ],
    ));
    col = col.push(parts::block(
        Some("Recover a lost account"),
        false,
        vec![
            hint("Lost the device that held your account? On this new device, ask your guardians to approve this device's key in its place."),
            line(vec![btn(icons, Some(Icon::LifeBuoy), "Recover with guardians", Kind::Outline, Some(rm(R::RecoverAccount)))]),
        ],
    ));
    col = col.push(
        row![
            Space::new().width(Length::Fill),
            btn(icons, None, "Cancel", Kind::Outline, Some(rm(R::Cancel))),
            btn(icons, None, "Sign and save", Kind::Primary, r.savable().then(|| rm(R::Save))),
        ]
        .spacing(S2),
    );
    col.into()
}

// ---- devices ----

fn devices_page<'a>(d: &'a devices::State, cx: &Cx<'a>, icons: &'a Icons) -> E<'a> {
    use devices::Msg as D;
    let dm = Msg::Devices;
    let list_el: E<'a> = match &d.devices {
        None => loading(),
        Some(Err(e)) => parts::error(e.as_str()),
        Some(Ok(all)) => list(
            all.iter()
                .map(|v| {
                    let end = if v.this_device { vec![] } else { vec![btn(icons, None, "Remove", Kind::Outline, Some(dm(D::Revoke(v.device_id.clone()))))] };
                    list_row(v.name.as_str(), devices::seen_line(v), end)
                })
                .collect(),
        ),
    };
    let has = cx.services.is_some();
    column![
        hint("Devices that hold your identity. Remove one to revoke its access."),
        list_el,
        link_code(d, icons, has),
        parts::block(
            Some("Approve a new device"),
            false,
            vec![
                hint("Paste the link code shown on the new device, then send back the grant it produces."),
                line(vec![
                    field("dissent://link/…", &d.code_in, Some(|v| Msg::Devices(D::CodeIn(v))), Some(dm(D::Approve))),
                    btn(icons, None, "Approve", Kind::Primary, (!d.code_in.trim().is_empty()).then(|| dm(D::Approve))),
                ]),
                line(vec![
                    field("The grant appears here", &d.grant_out, None::<fn(String) -> Msg>, None),
                    btn(icons, None, "Copy grant", Kind::Outline, (!d.grant_out.is_empty()).then(|| dm(D::CopyGrant))),
                ]),
            ],
        ),
        parts::block(
            Some("Link this device"),
            false,
            vec![
                hint("Paste the grant from a device that already has your identity."),
                line(vec![
                    field("Paste the grant from the other device", &d.grant_in, Some(|v| Msg::Devices(D::GrantIn(v))), None),
                    btn(icons, None, "Finish linking", Kind::Primary, (has && !d.busy && !d.grant_in.trim().is_empty()).then(|| dm(D::Finish))),
                ]),
            ],
        ),
    ]
    .spacing(S6)
    .into()
}

/// "Link a new device" and, once pressed, the code it made: to paste on the device that has the identity, or to scan
/// there from this screen.
fn link_code<'a>(d: &'a devices::State, icons: &'a Icons, has: bool) -> E<'a> {
    use devices::Msg as D;
    let make = line(vec![btn(icons, None, "Link a new device", Kind::Outline, has.then(|| Msg::Devices(D::LinkCode)))]);
    if d.link_code.is_empty() {
        return make;
    }
    let mut col = column![
        make,
        hint("On the device that has your identity, paste this code under Approve a new device, or scan it."),
        line(vec![
            field("Link code", &d.link_code, None::<fn(String) -> Msg>, None),
            btn(icons, None, "Copy", Kind::Outline, Some(Msg::Account(account::Msg::Copy { what: "Link code", value: d.link_code.clone() }))),
        ]),
    ]
    .spacing(S3);
    if let Some(qr) = d.link_qr.view() {
        col = col.push(qr);
    }
    col.into()
}

// ---- contacts & privacy ----

fn privacy_page<'a>(s: &'a State) -> E<'a> {
    use dissent_core::CallPolicy;
    use privacy::Edit;
    let Some(v) = s.privacy.view else { return loading() };
    let pe = |e: Edit| Msg::Privacy(privacy::Msg::Edit(e));
    let calls: Vec<E<'a>> = privacy::CALLS.iter().map(|(p, label)| radio_row(*label, *p, Some(v.calls), move |p: CallPolicy| pe(Edit::Calls(p)))).collect();
    let mut previews = vec![
        check("Show link previews in my messages", v.previews, true, move |on| pe(Edit::Previews(on))),
        hint("Dissent fetches each link from your device, so the site sees your IP address. Recipients never contact the site: they get the preview in your message."),
    ];
    if v.previews_blocked {
        previews.push(hint("Link previews are off while your IP address is hidden, since fetching a link would show your IP address to its site."));
    }
    let mut call_rows = vec![heading("Who can call you")];
    call_rows.extend(calls);
    call_rows.push(hint(
        "Covers direct and group calls to you, on this device. A call you don't take doesn't ring: its conversation shows a quiet missed call, and the caller sees an unanswered call. Server voice channels aren't calls to you, so anyone in the server can still join one you're in.",
    ));
    parts::blocks(vec![
        (
            Some("Adding by address"),
            vec![
                check("Let people add me by address", v.discovery, true, move |on| pe(Edit::Discovery(on))),
                hint("Your address is published on the Mainline DHT with your device ids, so people who have it can add you. Turning this off removes it. Contact links work either way."),
            ],
        ),
        (None, call_rows),
        (
            Some("Photos and videos"),
            vec![
                shell_check(s, "Remove identifying details from photos and videos by default", |v| !v.keep_photo_metadata, ShellEdit::StripPhotos),
                hint("Phones and cameras write where, when and with what a photo or video was made into the file, and editors add names. With this on, each photo, and each video that names the device it was recorded with, starts with \"Remove details\" on when you attach it: it goes as a copy without them, called photo.jpg or video.mp4. You can change it for each file before sending. The file on your computer stays as it is."),
            ],
        ),
        (
            Some("Website handles"),
            vec![
                shell_check(s, "Ask a public DNS resolver when mine does not answer", |v| v.dns_public_fallback, ShellEdit::DnsFallback),
                hint("A handle like @example.com is checked only when you open that person's profile or point at the handle. Checking it asks your DNS resolver about example.com, and whoever runs that domain can see the lookup. With this on, a lookup your resolver cannot answer also goes to Cloudflare's public resolver (1.1.1.1)."),
            ],
        ),
        (Some("Link previews"), previews),
        (
            Some("Friends"),
            vec![
                check("Show my friends list to my friends", v.friends_shared, true, move |on| pe(Edit::FriendsShared(on))),
                hint("Your friends see the full list of your contacts, not only the ones they have in common with you. Strangers and server members never see it."),
            ],
        ),
    ])
}

// ---- offline delivery ----

fn inbox_page<'a>(i: &'a pages::Inbox, icons: &'a Icons) -> E<'a> {
    use pages::InboxMsg as I;
    let im = Msg::Inbox;
    let ids = i.ids();
    let full = i.full();
    let mut blocks: Vec<(Option<&'a str>, Vec<E<'a>>)> = Vec::new();
    blocks.push((
        None,
        vec![hint(
            "An inbox is an always-on device that holds your direct messages while you are offline, such as a seeder you run or a friend’s computer. It keeps them encrypted and cannot read them. Your contacts deliver there when you are away, and your devices collect from it when you come back.",
        )],
    ));
    if let Some(h) = i.host.as_ref().filter(|h| !h.notices.is_empty()) {
        let rows = h
            .notices
            .iter()
            .map(|n| {
                let when = dissent_ui_model::time::stamp_label(n.ts_ms as i64, &chrono::Local, dissent_ui_model::time::Locale::EnUs);
                let end = if n.on && !n.chosen && !ids.contains(&n.device) {
                    vec![btn(icons, None, "Use as inbox", Kind::Primary, (!full).then(|| im(I::Add(n.device.clone()))))]
                } else {
                    vec![]
                };
                list_row(rules::inbox_notice_text(&n.name, n.on), when, end)
            })
            .collect();
        blocks.push((Some("Notices"), vec![list(rows)]));
    }
    let chosen: E<'a> = match &i.chosen {
        None => hint("Asking your inboxes…"),
        Some(v) if v.is_empty() => hint("No inbox yet. Messages reach you only while one of your devices is online."),
        Some(v) => list(
            v.iter()
                .map(|x| list_row(pages::inbox_owner(x), pages::inbox_line(x), vec![btn(icons, None, "Remove", Kind::Outline, Some(im(I::Remove(x.device.clone()))))]))
                .collect(),
        ),
    };
    blocks.push((Some("Your inboxes"), vec![chosen, line(vec![btn(icons, None, "Check again", Kind::Outline, Some(im(I::CheckAgain)))])]));
    let mut add = vec![
        hint("Devices that offer to hold your messages: your other devices with their inbox switched on, and friends and seeders that agreed to. Looking asks each of them, so they learn you looked."),
        line(vec![btn(icons, None, if i.finding { "Looking…" } else { "Find devices that offer" }, Kind::Primary, (!i.finding && !full).then(|| im(I::Find)))]),
    ];
    if full {
        add.push(hint(format!("You have {} inboxes, the most there can be. Remove one to add another.", dissent_core::MAX_INBOXES)));
    }
    match &i.offers {
        None => {}
        Some(o) if o.is_empty() => add.push(hint("No device offers yet. Ask a friend to turn on “Hold messages for” you, or start a seeder with --inbox-for and your address.")),
        Some(o) => add.push(list(
            o.iter()
                .map(|x| list_row(pages::inbox_owner(x), pages::inbox_line(x), vec![btn(icons, None, "Use as inbox", Kind::Primary, (!full).then(|| im(I::Add(x.device.clone()))))]))
                .collect(),
        )),
    }
    add.push(line(vec![
        field("Device id", &i.manual, Some(|v| Msg::Inbox(I::Manual(v))), None),
        btn(icons, None, "Add by id", Kind::Outline, (!full && !i.manual.trim().is_empty()).then(|| im(I::AddManual))),
    ]));
    blocks.push((Some("Add an inbox"), add));
    blocks.push((
        Some("What an inbox learns"),
        vec![
            hint("• Who you are, and the ids of your devices."),
            hint("• Who sent each message, how big it is and when, and when you come back to collect."),
            hint("• The name and members of a group someone adds you to while you are away."),
            hint("• Not what the messages say, or your contacts list."),
            hint("Choose people you trust with that. An inbox keeps each message for up to 30 days."),
        ],
    ));
    if let Some(h) = &i.host {
        let held = if h.stats.envelopes > 0 {
            format!(" It holds {} now, {}.", rules::plural(h.stats.envelopes as u64, "message"), format::format_size(Some(h.stats.bytes)))
        } else {
            String::new()
        };
        let mut rows = vec![
            hint(format!(
                "This device keeps messages for the people you tick while they are offline, and they can pick it as an inbox. Turn this on only on a computer that stays on.{held}"
            )),
            check("Hold my own messages on this device, for my other devices", h.stats.serving, true, |on| Msg::Inbox(I::ServeOwn(on))),
        ];
        if h.people.is_empty() {
            rows.push(hint("Add friends to hold messages for them."));
        }
        for (root, name) in &h.people {
            let hosted = h.hosted.iter().find(|x| &x.root == root);
            let at_cap = hosted.is_none() && h.hosted.len() >= dissent_core::MAX_HOSTED;
            let label = match hosted {
                Some(x) if x.envelopes > 0 => format!("Hold messages for {name} · {} waiting", rules::plural(u64::from(x.envelopes), "message")),
                _ => format!("Hold messages for {name}"),
            };
            let root = root.clone();
            rows.push(
                iced::widget::checkbox(hosted.is_some())
                    .label(label)
                    .size(20)
                    .spacing(S3)
                    .text_size(FS_BODY)
                    .on_toggle_maybe((!at_cap).then_some(move |on| Msg::Inbox(I::HostFor(root.clone(), on))))
                    .style(style::checkbox::default)
                    .into(),
            );
        }
        blocks.push((Some("Hold messages for others"), rows));
    }
    parts::blocks(blocks)
}

// ---- appearance ----

fn appearance_page<'a>(s: &'a State) -> E<'a> {
    let p = *s.prefs();
    let looks: Vec<E<'a>> = vec![
        heading("Theme"),
        radio_row("Dark", Look::Dark, Some(p.look), move |l| Msg::SetPrefs(UiPrefs { look: l, ..p })),
        radio_row("Light", Look::Light, Some(p.look), move |l| Msg::SetPrefs(UiPrefs { look: l, ..p })),
    ];
    let density = vec![
        heading("Message density"),
        radio_row("Cozy", Density::Cozy, Some(p.density), move |d| Msg::SetPrefs(UiPrefs { density: d, ..p })),
        radio_row("Compact", Density::Compact, Some(p.density), move |d| Msg::SetPrefs(UiPrefs { density: d, ..p })),
    ];
    let mut scale = vec![heading("Font scale")];
    for f in FONT_SCALES {
        scale.push(radio_row(format!("{f}%"), f, Some(p.font_scale), move |f| Msg::SetPrefs(UiPrefs { font_scale: f, ..p })));
    }
    let note = s.shell().and_then(|v| v.start_at_login_note).unwrap_or("It starts in the tray when “Keep Dissent running” is on.");
    let login_enabled = s.shell().is_some_and(|v| v.start_at_login_available);
    let login = match s.shell() {
        Some(v) => check("Open Dissent when you sign in", v.start_at_login, login_enabled, |on| Msg::Shell(ShellEdit::StartAtLogin(on))),
        None => check("Open Dissent when you sign in", false, false, |_| Msg::Dismiss),
    };
    parts::blocks(vec![
        (None, looks),
        (None, density),
        (None, scale),
        (
            Some("Text & messages"),
            vec![
                shell_check(s, "Convert emoticons to emoji", |v| !v.emoticons_as_text, ShellEdit::ConvertEmoticons),
                hint("Typing :D, :P or <3 sends 😄, 😛 or ❤️. Put a backslash before one to keep it as typed, like \\:D."),
            ],
        ),
        (
            Some("Window"),
            vec![
                shell_check(s, "Keep Dissent running when the window is closed", |v| v.keep_running, ShellEdit::KeepRunning),
                hint("Dissent stays in the tray, so your servers stay available. Quit from the tray menu to close it."),
                login,
                hint(note),
            ],
        ),
    ])
}

// ---- notifications & sounds ----

fn sounds_page<'a>(s: &'a State) -> E<'a> {
    let p = *s.prefs();
    let snd = p.sounds;
    let off = !snd.enabled;
    let with = move |f: dissent_ui_model::ui_prefs::Sounds| Msg::SetPrefs(UiPrefs { sounds: f, ..p });
    let content: Vec<E<'a>> = NotifyContent::ALL
        .iter()
        .map(|c| radio_row(c.label(), *c, Some(snd.content), move |c| with(dissent_ui_model::ui_prefs::Sounds { content: c, ..snd })))
        .collect();
    let mut shown = vec![heading("Show in notifications")];
    shown.extend(content);
    shown.push(hint("Notifications can show on the lock screen and stay in the system's notification history. Reminders follow this too."));
    let volume = row![
        text("Level").size(FS_UI),
        slider(0..=100u8, snd.volume, move |v| with(dissent_ui_model::ui_prefs::Sounds { volume: v, ..snd }))
            .step(VOLUME_STEP)
            .style(style::slider::default)
            .width(Length::Fill),
        text(format!("{}%", snd.volume)).size(FS_UI).width(48),
    ]
    .spacing(S3)
    .align_y(Alignment::Center);
    let volume: E<'a> = volume.into();
    parts::blocks(vec![
        (
            Some("Sounds"),
            vec![
                check("Play sounds", snd.enabled, true, move |on| with(dissent_ui_model::ui_prefs::Sounds { enabled: on, ..snd })),
                hint("Do Not Disturb silences message and call sounds. Incoming calls still ring."),
            ],
        ),
        (
            Some("What plays"),
            vec![
                check("Message notifications", snd.messages, !off, move |on| with(dissent_ui_model::ui_prefs::Sounds { messages: on, ..snd })),
                check("Call and voice sounds", snd.calls, !off, move |on| with(dissent_ui_model::ui_prefs::Sounds { calls: on, ..snd })),
                check("Ringtone", snd.ringtone, !off, move |on| with(dissent_ui_model::ui_prefs::Sounds { ringtone: on, ..snd })),
                shell_check(s, "Desktop notifications", |v| !v.notifications_muted, ShellEdit::Notifications),
            ],
        ),
        (None, shown),
        (Some("Volume"), vec![volume]),
    ])
}

// ---- voice ----

fn voice_page<'a>(s: &'a State, cx: &Cx<'a>, icons: &'a Icons) -> E<'a> {
    use voice::Msg as V;
    let vm = Msg::Voice;
    let v = &s.voice;
    let Some(set) = v.settings.as_ref() else { return if cx.services.is_some() { loading() } else { needs_app() } };
    let mut blocks: Vec<(Option<&'a str>, Vec<E<'a>>)> = Vec::new();

    let devices: E<'a> = match v.devices.as_ref() {
        Some(d) => {
            let shown = |chosen: &Option<String>, fallback: &Option<String>| chosen.clone().unwrap_or_else(|| voice::system_label(fallback.as_deref()));
            row![
                select(icons, "Microphone", shown(&d.input, &d.default_input), s.open_select(Select::Input), Msg::OpenSelect(Select::Input), Msg::Menu),
                select(icons, "Speaker", shown(&d.output, &d.default_output), s.open_select(Select::Output), Msg::OpenSelect(Select::Output), Msg::Menu),
            ]
            .spacing(S4)
            .into()
        }
        None if s.hooks().audio => loading(),
        None => hint("Devices are listed in the desktop app."),
    };
    blocks.push((Some("Devices"), vec![devices]));

    let volume = |label: &'a str, value: u32, f: fn(u32) -> V| -> E<'a> {
        row![
            text(label).size(FS_UI).width(160),
            slider(0..=MAX_VOLUME, value, move |x| Msg::Voice(f(x))).style(style::slider::default).width(Length::Fill),
            text(format!("{value}%")).size(FS_UI).width(48),
        ]
        .spacing(S3)
        .align_y(Alignment::Center)
        .into()
    };
    blocks.push((
        Some("Volume"),
        vec![volume("Microphone Volume", set.input_volume, V::InputVolume), volume("Speaker Volume", set.output_volume, V::OutputVolume)],
    ));

    let mut mic = vec![hint("Plays your microphone back through your speaker. Use headphones, or the sound feeds back.")];
    let lit = rules::lit_bars(v.db);
    let bars = (0..METER_BARS).map(|i| {
        let on = i < lit;
        container(Space::new())
            .width(4)
            .height(16)
            .style(move |t: &iced::Theme| {
                let p = Palette::of(t);
                container::Style { background: Some(Background::Color(if on { p.success_text } else { p.border })), border: iced::border::rounded(2), ..Default::default() }
            })
            .into()
    });
    mic.push(
        row![
            btn(icons, Some(Icon::Mic), if v.testing { "Stop Mic Test" } else { "Mic Test" }, if v.testing { Kind::Primary } else { Kind::Outline }, v.running.then(|| vm(V::ToggleTest))),
            Row::with_children(bars).spacing(2).align_y(Alignment::Center),
        ]
        .spacing(S4)
        .align_y(Alignment::Center)
        .into(),
    );
    if let Some(e) = v.error.as_deref() {
        mic.push(parts::warn(e));
    }
    blocks.push((Some("Mic Test"), mic));

    let mut profile = vec![heading("Input Profile")];
    for (p, label, sub) in voice::PROFILES {
        profile.push(radio_with(label, sub, p, Some(set.profile), |p| Msg::Voice(V::Profile(p))));
    }
    if set.profile != Profile::Custom {
        profile.push(hint(rules::preset_note(set.profile == Profile::Studio)));
    }
    blocks.push((None, profile));

    if set.profile == Profile::Custom {
        let noise = if set.noise_suppression == NoiseMode::Standard { "Standard" } else { "None" };
        blocks.push((
            Some("Processing"),
            vec![
                select(icons, "Noise Suppression", noise, s.open_select(Select::Noise), Msg::OpenSelect(Select::Noise), Msg::Menu),
                check("Echo Cancellation", set.echo_cancellation, true, |on| Msg::Voice(V::EchoCancellation(on))),
            ],
        ));
        blocks.push((Some("Advanced"), vec![check("Automatic Gain Control", set.agc, true, |on| Msg::Voice(V::Agc(on)))]));
    }

    let p = *s.prefs();
    blocks.push((
        Some("Video"),
        vec![
            check("Hardware video decoding (experimental)", p.hardware_video, true, move |on| Msg::SetPrefs(UiPrefs { hardware_video: on, ..p })),
            // The web build's WebCodecs opt-in. The native app decodes call video in software (OpenH264, rav1d) on its
            // own worker threads, with no GPU decoder to switch to, so the choice is kept for the profile only.
            hint("This app always decodes video in software, off the window's thread. The choice is saved for builds that can decode on the GPU."),
        ],
    ));

    let engine = if set.echo_engine == EchoEngineChoice::WebRtc { "WebRTC AEC3 (experimental)" } else { "Standard (current)" };
    blocks.push((
        Some("Echo Cancellation Engine"),
        vec![
            select(icons, "Engine", engine, s.open_select(Select::Echo), Msg::OpenSelect(Select::Echo), Msg::Menu),
            hint("WebRTC AEC3 replaces our echo canceller, noise suppression and gain control while it is selected. Switching during a call restarts the processing."),
        ],
    ));

    let auto = set.auto_sensitivity;
    let shown = match (auto, v.live_threshold) {
        (true, Some(t)) => t.round(),
        _ => set.threshold_db.round(),
    };
    let lit = (rules::level_position(v.db) * 100.0).round() as u16;
    let bar = |portion: u16, on: bool| -> E<'a> {
        container(Space::new())
            .width(Length::FillPortion(portion))
            .height(6)
            .style(move |t: &iced::Theme| {
                let p = Palette::of(t);
                container::Style { background: Some(Background::Color(if on { p.success_text } else { p.border })), ..Default::default() }
            })
            .into()
    };
    let mut meter = Row::new().width(Length::Fill);
    if lit > 0 {
        meter = meter.push(bar(lit, true));
    }
    if lit < 100 {
        meter = meter.push(bar(100 - lit, false));
    }
    let sens_slider = if auto {
        slider(SCALE_MIN..=SCALE_MAX, shown, |_| Msg::Dismiss).style(style::slider::default)
    } else {
        slider(SCALE_MIN..=SCALE_MAX, set.threshold_db.round(), |x| Msg::Voice(V::Threshold(x))).step(1.0f32).style(style::slider::default)
    };
    blocks.push((
        Some("Input Sensitivity"),
        vec![
            check("Automatically Adjust Input Sensitivity", auto, true, |on| Msg::Voice(V::AutoSensitivity(on))),
            meter.into(),
            sens_slider.into(),
            row![hint(rules::sensitivity_note(auto)), Space::new().width(Length::Fill), text(format!("{shown} dB")).size(FS_SM)].align_y(Alignment::Center).into(),
        ],
    ));

    let mut ptt = vec![check("Push to Talk", set.push_to_talk, true, |on| Msg::Voice(V::PushToTalk(on)))];
    if set.push_to_talk {
        let label = if v.binding { "Press a key…".to_string() } else { rules::key_label(set.ptt_key.as_deref()) };
        ptt.push(
            button(text(label).size(FS_UI).font(fonts::MEDIUM))
                .padding([6.0, S3])
                .style(if v.binding { style::button::primary } else { style::button::outline })
                .on_press(vm(if v.binding { V::BindCancel } else { V::Bind }))
                .into(),
        );
    }
    ptt.push(hint("Hold the key to talk. It works while Dissent is in the background."));
    blocks.push((Some("Push to Talk"), ptt));
    parts::blocks(blocks)
}

// ---- keybinds ----

/// The app's shortcuts (`keyboard-shortcuts.tsx`).
pub const SHORTCUTS: [(&str, &str); 7] = [
    ("Ctrl + K", "Open the quick switcher"),
    ("Ctrl + ,", "Open Settings"),
    ("Alt + Up / Down", "Previous or next channel or conversation"),
    ("Alt + Shift + Up / Down", "Previous or next unread"),
    ("Esc", "Close a dialog or Settings; in a DM or group, back to Friends"),
    ("Up / Down on the server list", "Move between servers"),
    ("Enter / Shift + Enter", "Send a message / new line"),
];

fn keybinds_page<'a>(s: &'a State, icons: &'a Icons) -> E<'a> {
    let rows: Vec<E<'a>> = SHORTCUTS
        .iter()
        .map(|(keys, what)| {
            row![container(text(*keys).size(FS_SM).font(fonts::MONO).style(style::text::strong)).width(220), text(*what).size(FS_UI)]
                .spacing(S3)
                .align_y(Alignment::Center)
                .into()
        })
        .collect();
    let ptt = s.voice.settings.as_ref().and_then(|v| v.ptt_key.as_deref()).map(|k| rules::key_label(Some(k)));
    let ptt_line = match ptt {
        Some(k) => format!("Push to talk: {k}. Change it under Voice."),
        None => "Push to talk has no key yet. Set one under Voice.".to_string(),
    };
    parts::blocks(vec![(Some("Shortcuts"), rows), (Some("Push to talk"), vec![hint(ptt_line), line(vec![btn(icons, None, "Open Voice", Kind::Outline, Some(Msg::Nav(Page::Voice)))])])])
}

// ---- downloads ----

fn downloads_page<'a>(s: &'a State, icons: &'a Icons) -> E<'a> {
    use pages::DownloadsMsg as Dl;
    let d = &s.downloads;
    let dlm = Msg::Downloads;
    let Some(t) = d.transfer.as_ref() else { return loading() };
    let mut folder = vec![heading("Save downloads to"), parts::code(t.download_dir.as_str())];
    if let Some(p) = d.dir_error.as_deref().or(t.download_dir_problem.as_deref()) {
        folder.push(parts::error(p));
    }
    let mut buttons = vec![btn(icons, Some(Icon::FolderOpen), "Change", Kind::Outline, Some(dlm(Dl::ChangeDir)))];
    if !t.download_dir_is_default {
        buttons.push(btn(icons, None, "Reset to default", Kind::Ghost, Some(dlm(Dl::ResetDir))));
    }
    folder.push(line(buttons));
    folder.push(hint("Downloads already running finish in the folder they started in. New ones and retries use this one."));

    let limit = |upload: bool| -> E<'a> {
        let f = d.field(upload);
        let saved = d.saved(upload);
        let (label, which) = if upload { ("Largest file I share", Select::UploadUnit) } else { ("Largest file I download", Select::DownloadUnit) };
        let note: E<'a> = match f.parsed() {
            Err(e) => parts::error(e),
            Ok(_) if upload && saved > RELEASED_LIMIT => hint(OLDER_VERSIONS_NOTE),
            Ok(_) if upload => hint("A server can set a lower limit for what its members share."),
            Ok(_) => hint("Larger files never download on their own. You can still choose to download one."),
        };
        column![
            text(label).size(FS_SM).style(style::text::muted),
            line(vec![
                container(field("10", &f.text, Some(move |v| Msg::Downloads(Dl::Text(upload, v))), None)).width(120).into(),
                container(select(icons, "", f.unit.label(), s.open_select(which), Msg::OpenSelect(which), Msg::Menu)).width(96).into(),
                btn(icons, None, "Save", Kind::Outline, f.changed(saved).then(|| dlm(Dl::SaveLimit(upload)))),
            ]),
            note,
        ]
        .spacing(S1)
        .into()
    };
    let mut blocks = vec![(None, folder), (Some("Size limits"), vec![limit(true), limit(false)])];
    if let Some(st) = d.stats.as_ref() {
        blocks.push((Some("Storage"), pages::storage_rows(st).into_iter().map(|(k, v)| status_row(k, v)).collect()));
    }
    let _ = format::MAX_LIMIT;
    parts::blocks(blocks)
}

fn status_row<'a>(label: &'static str, value: String) -> E<'a> {
    row![container(text(label).size(FS_SM).style(style::text::muted)).width(160), text(value).size(FS_SM).style(style::text::strong)]
        .spacing(S3)
        .into()
}

// ---- network ----

fn network_page<'a>(s: &'a State, cx: &Cx<'a>, icons: &'a Icons) -> E<'a> {
    use network::Msg as N;
    let n = &s.network;
    let nm = Msg::Network;
    let Some(d) = n.draft.as_ref() else { return if cx.services.is_some() { loading() } else { needs_app() } };
    let mut blocks: Vec<(Option<&'a str>, Vec<E<'a>>)> = Vec::new();

    let status: Vec<E<'a>> = match &n.net {
        None => vec![loading()],
        Some(Err(())) => vec![hint("Status unavailable")],
        Some(Ok(net)) => network::rows(net).into_iter().map(|(k, v)| status_row(k, v)).collect(),
    };
    blocks.push((Some("Status"), status));

    let choice = IpChoice::of(d.hide_ip, d.tor);
    let mut privacy = vec![heading("Hide my IP address")];
    for c in IpChoice::ALL {
        privacy.push(radio_with(c.label(), c.hint(), c, Some(choice), |c| Msg::Network(N::HideIp(c))));
    }
    if choice == IpChoice::Tor {
        privacy.push(heading("Which Tor"));
        let builtin = d.tor_builtin();
        for b in [true, false] {
            let (label, sub) = rules::tor_choice(b);
            privacy.push(radio_with(label, sub, b, Some(builtin), |b| Msg::Network(N::WhichTor(b))));
        }
        if !builtin {
            privacy.push(line(vec![
                container(field("127.0.0.1:9050", &n.socks, Some(|v| Msg::Network(N::Socks(v))), None)).width(200).into(),
                btn(icons, None, "Use this port", Kind::Outline, (!n.saving && n.socks.trim() != d.tor_socks).then(|| nm(N::UseSocks))),
            ]));
            privacy.push(hint("Tor listens on 127.0.0.1:9050; Tor Browser on 127.0.0.1:9150, while it is open."));
        }
    }
    if choice != IpChoice::Off {
        let home = match &n.relays {
            Some(Ok(r)) => r.home.as_deref(),
            _ => None,
        };
        privacy.push(hint(rules::hide_ip_status(choice, n.tor_line().as_ref(), home, &n.socks)));
    }
    blocks.push((Some("Privacy"), privacy));

    let mut relays = vec![
        check("Use relays offered by my servers", d.use_community_relays, true, |on| Msg::Network(N::CommunityRelays(on))),
        hint("Each relay you use can see your IP address. Off, your servers' relays are neither measured nor used, and only your relays and the defaults are."),
    ];
    match &n.relays {
        None => relays.push(loading()),
        Some(Err(_)) => relays.push(hint("Relay status unavailable")),
        Some(Ok(r)) => {
            relays.push(line(vec![
                text(format!("Home relay: {}", r.home.as_deref().unwrap_or("none yet"))).size(FS_UI).width(Length::Fill).into(),
                btn(icons, Some(Icon::RefreshCw), "Refresh", Kind::Outline, Some(nm(N::Refresh))),
            ]));
            if r.relays.is_empty() {
                relays.push(hint("No relays yet. They appear once the node starts."));
            } else {
                let pin_full = d.pinned.len() >= rules::PIN_LIMIT;
                let rows = r
                    .relays
                    .iter()
                    .map(|row| {
                        let off = d.disabled.contains(&row.url);
                        let pinned = d.pinned.contains(&row.url);
                        let mut end = vec![
                            text(rules::relay_latency(off, row.in_use, row.latency_ms)).size(FS_SM).width(80).into(),
                            text(rules::relay_state(off, row.home, row.in_use)).size(FS_SM).width(72).into(),
                            btn(icons, None, if pinned { "Unpin" } else { "Pin" }, Kind::Outline, (pinned || !(off || pin_full)).then(|| nm(N::Pin(row.url.clone())))),
                        ];
                        if row.source == "community" {
                            end.push(text("Set by community").size(FS_SM).style(style::text::muted).into());
                        } else {
                            end.push(btn(icons, None, if off { "Turn on" } else { "Turn off" }, Kind::Outline, (!(pinned && !off)).then(|| nm(N::TurnOff(row.url.clone())))));
                        }
                        let mut source = rules::relay_source_text(row.source, row.host.as_deref());
                        if row.verified {
                            source.push_str(" · Verified");
                        }
                        list_row(row.url.as_str(), source, end)
                    })
                    .collect();
                relays.push(list(rows));
            }
            relays.push(hint(
                "The node uses the fastest relay it can reach as home, and moves to a faster one when it measures one. Relays that do not answer stay listed and are not used. Relays a community names stay on this device until its owners or admins remove them.",
            ));
        }
    }
    blocks.push((Some("Relays"), relays));

    let mut host = vec![hint(
        "A relay you run carries encrypted traffic for the members of a server you belong to. Run it with the relay service on a machine with a domain name and a valid certificate. The guide covers the setup.",
    ), line(vec![btn(icons, Some(Icon::ExternalLink), "Open the guide", Kind::Ghost, Some(Msg::Out(super::Out::OpenLink(rules::HOSTING_GUIDE.to_string()))))])];
    if n.servers.is_empty() {
        host.push(hint("Join a server to host a relay for it."));
    } else {
        let name = n.host_server().and_then(|id| n.servers.iter().find(|(i, _)| i == id)).map(|(_, name)| name.clone()).unwrap_or_default();
        host.push(select(icons, "Server", name, s.open_select(Select::HostServer), Msg::OpenSelect(Select::HostServer), Msg::Menu));
        host.push(line(vec![
            field("https://relay.example.org", &n.host_url, Some(|v| Msg::Network(N::HostUrl(v))), None),
            btn(icons, None, "Check my relay", Kind::Outline, (!n.checking && !n.host_url.trim().is_empty()).then(|| nm(N::CheckRelay))),
        ]));
        if let Some((_, r)) = &n.checked {
            host.push(hint(network::check_text(r)));
        }
        host.push(line(vec![btn(icons, None, "Publish to this server", Kind::Outline, n.passed().is_some().then(|| nm(N::Publish)))]));
        host.push(hint("The check is feedback only: it never counts toward a server's level. Publishing replaces the relays you publish for this server with this one."));
    }
    blocks.push((Some("Host a relay for your servers"), host));

    let empty = !d.use_public_relays && d.relays.is_empty();
    let mut add = vec![
        check("Use public n0 relays", d.use_public_relays, true, |on| Msg::Network(N::PublicRelays(on))),
        hint("With public relays on, your relays are added to number0’s. With it off, only your relays are used, and you need at least one. Each must be an https URL."),
        check("Find devices through number0’s directory", d.use_n0_lookup, true, |on| Msg::Network(N::N0Lookup(on))),
        hint("Faster to connect. number0 sees your device ID and addresses."),
    ];
    if !d.relays.is_empty() {
        add.push(list(d.relays.iter().map(|r| list_row(r.as_str(), "Yours", vec![parts::icon_btn(icons, Icon::X, "Remove", Some(nm(N::RemoveCustom(r.clone()))))])).collect()));
    }
    add.push(line(vec![
        field("https://relay.example.org", &n.url, Some(|v| Msg::Network(N::Url(v))), Some(nm(N::AddRelay))),
        btn(icons, None, "Add relay", Kind::Outline, Some(nm(N::AddRelay))),
    ]));
    if !n.status.is_empty() {
        add.push(hint(n.status.as_str()));
    }
    if empty {
        add.push(parts::warn(dissent_app::network::EMPTY_OFF_MESSAGE));
    }
    add.push(line(vec![btn(icons, None, "Save network settings", Kind::Primary, (!empty && !n.saving).then(|| nm(N::Save(d.clone()))))]));
    blocks.push((Some("Add or turn off relays"), add));

    blocks.push((
        Some("Local network"),
        vec![
            check("Find people on the same network", d.lan_discovery, true, |on| Msg::Network(N::Lan(on))),
            hint("Off by default. While it is on, your device announces a token that changes every ten minutes, so others on the network cannot tell which community or device it belongs to. Devices exchange identities only after both prove they share a community. Saving restarts the connection."),
        ],
    ));
    blocks.push((
        Some("Website handles"),
        vec![shell_check(s, "Ask a public DNS resolver when mine does not answer", |v| v.dns_public_fallback, ShellEdit::DnsFallback)],
    ));
    parts::blocks(blocks)
}

// ---- updates and about ----

fn version_line() -> String {
    format!("Dissent {}", dissent_app::updates::current_version())
}

fn updates_page<'a>(u: &'a pages::Updates, icons: &'a Icons) -> E<'a> {
    use pages::UpdatesMsg as U;
    let hidden = u.policy.as_ref().is_some_and(|p| p.hidden_ip);
    let mut top = vec![
        text(version_line()).size(FS_BODY).style(style::text::strong).into(),
        line(vec![btn(icons, Some(Icon::Download), if hidden { rules::CHECK_SHOWS_IP } else { "Check for updates" }, Kind::Outline, (!u.checking).then(|| Msg::Updates(U::Check)))]),
    ];
    if hidden {
        top.push(hint(rules::HIDDEN_IP_UPDATES));
    }
    if !u.status.is_empty() {
        top.push(hint(u.status.as_str()));
    }
    if u.found.is_some() {
        top.push(line(vec![btn(icons, None, "View update", Kind::Primary, Some(Msg::Updates(U::View)))]));
    }
    top.push(hint("Decentralised chat. Your identity and messages stay on your devices and in the network, with no central server."));
    let links = pages::LICENSES.iter().map(|(label, url)| btn(icons, Some(Icon::ExternalLink), *label, Kind::Ghost, Some(Msg::Updates(U::Link(url.to_string()))))).collect();
    parts::blocks(vec![
        (None, top),
        (Some("Licenses"), vec![hint("Dissent is licensed under MIT or Apache-2.0. Icons by Lucide (ISC)."), line(links)]),
    ])
}

fn about_page<'a>(u: &'a pages::Updates, icons: &'a Icons) -> E<'a> {
    use pages::UpdatesMsg as U;
    let mut top = vec![
        text(format!("Version {}", dissent_app::updates::current_version())).size(FS_BODY).style(style::text::strong).into(),
        hint("Free, open-source and peer-to-peer. Published under the MIT License or the Apache License 2.0, at your choice."),
    ];
    if let Some(p) = u.policy.as_ref().filter(|p| p.hidden_ip) {
        top.push(hint(rules::HIDDEN_IP_UPDATES));
        if p.remind {
            top.push(line(vec![btn(icons, None, rules::CHECK_SHOWS_IP, Kind::Outline, (!u.checking).then(|| Msg::Updates(U::Check)))]));
        }
        if !u.status.is_empty() {
            top.push(hint(u.status.as_str()));
        }
    }
    parts::blocks(vec![
        (Some("Dissent"), top),
        (
            Some("Legal"),
            vec![
                line(vec![btn(icons, Some(Icon::FileText), disclaimer::TITLE, Kind::Outline, Some(Msg::Disclaimer(true)))]),
                hint(format!("The notice you accepted when you started Dissent. Last updated {}.", disclaimer::updated(DISCLAIMER))),
            ],
        ),
    ])
}

fn disclaimer_layer<'a>(icons: &Icons) -> Layer<'a, Msg> {
    let mut col = Column::new().spacing(S3);
    col = col.push(text(format!("Last updated: {}", disclaimer::updated(DISCLAIMER))).size(FS_SM).style(style::text::muted));
    for b in disclaimer::blocks(DISCLAIMER) {
        col = col.push(match b {
            Block::Heading(h) => Element::from(text(h).size(FS_UI).font(fonts::SEMIBOLD).style(style::text::strong)),
            Block::Paragraph(p) => text(p).size(FS_SM).into(),
        });
    }
    let body = container(crate::ui::scroll(col.padding([0.0, S2]))).height(420);
    let close = button(text("Close").font(fonts::SEMIBOLD).size(14)).padding([10.0, 20.0]).style(style::button::primary).on_press(Msg::Disclaimer(false));
    let d = modal::dialog(disclaimer::TITLE).push(body).action(close).close(icons, Msg::Disclaimer(false)).wide();
    Layer::new(d, Some(Msg::Disclaimer(false)))
}
