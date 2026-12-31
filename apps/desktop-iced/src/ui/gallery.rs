//! The atomic gallery: every atom and molecule of the kit on one page, with the generic organisms (dialog, confirm,
//! context menu, popover, toasts, header bar, card) live on it. The tests drive it in `iced_test`'s headless simulator
//! the way a user would; `screenshots` (ignored) renders it in both modes to `target/ui-shots/atomic/` (or
//! `$DISSENT_UI_SHOTS`). Add each new atom or molecule here (`docs/design/21-atomic-ui.md`).

use iced::widget::{button, column, container, row, text, text_editor, Space};
use iced::{keyboard, mouse, Alignment, Element, Event, Length, Point, Size};
use iced_test::simulator::Simulator;

use super::atoms::{self, Avatar, AvatarSize, ButtonKind, Compact, Native, Pill, Presence, TipPosition};
use super::icons::Icon;
use super::molecules::{self, CalloutKind, Help, Mark, MenuRow, ToastKind};
use super::organisms::{self, menu, Confirm, Entry, Item, Layer, Menu, MenuMsg, Outcome, ToastMsg, Toasts};
use super::templates;
use super::{fonts, palette, style, tokens, Kit, Mode, Placement};

#[derive(Clone, Debug, PartialEq, Eq)]
enum Act {
    Read,
    Mute(u32),
    Leave,
    Undo,
}

#[derive(Clone, Debug)]
enum Msg {
    OpenMenu(iced::Vector),
    Menu(MenuMsg),
    OpenDialog,
    CloseDialog,
    AskLeave,
    Confirmed(Act),
    CancelConfirm,
    Toast(ToastMsg<Act>),
    Popover(bool),
    Switch(bool),
    Check(bool),
    Radio(u8),
    Slide(f32),
    Input(String),
    Edit(text_editor::Action),
    Noop,
}

struct Gallery {
    kit: Kit,
    menu: Option<Menu<Act>>,
    dialog: bool,
    confirm: Option<Confirm<Act>>,
    toasts: Toasts<Act>,
    popover: bool,
    switch: bool,
    check: bool,
    radio: Option<u8>,
    slide: f32,
    input: String,
    notes: text_editor::Content,
    picked: Vec<Act>,
    picture: iced::widget::image::Handle,
}

fn sample_menu() -> Menu<Act> {
    Menu::new(vec![
        Entry::header("Book Club"),
        Item::new("Mark As Read", Act::Read).icon(Icon::Check).into(),
        Item::new("Invite People", Act::Read).icon(Icon::UserPlus).disabled(true).into(),
        Entry::Separator,
        Item::submenu(
            "Mute Server",
            vec![
                Item::new("For 15 Minutes", Act::Mute(15)).into(),
                Item::new("For 1 Hour", Act::Mute(60)).into(),
                Entry::Separator,
                Item::new("Until I turn it back on", Act::Mute(0)).into(),
            ],
        )
        .icon(Icon::BellOff)
        .into(),
        Item::new("Hide Muted Channels", Act::Read).checked(true).into(),
        Item::new("All Messages", Act::Read).radio(false).subtitle("Notify for every message").into(),
        Item::new("Only @mentions", Act::Read).radio(true).into(),
        Entry::Separator,
        Item::new("Leave Server", Act::Leave).icon(Icon::LogOut).danger().into(),
    ])
}

impl Gallery {
    fn new(mode: Mode) -> Self {
        let mut rgba = Vec::with_capacity(64 * 64 * 4);
        for y in 0..64u32 {
            for x in 0..64u32 {
                rgba.extend_from_slice(&[(x * 4) as u8, 80, (y * 4) as u8, 255]);
            }
        }
        Self {
            kit: Kit::new(mode),
            menu: None,
            dialog: false,
            confirm: None,
            toasts: Toasts::default(),
            popover: false,
            switch: true,
            check: true,
            radio: Some(1),
            slide: 60.0,
            input: String::new(),
            notes: text_editor::Content::with_text("A text area: three rows, 16 px text."),
            picked: Vec::new(),
            picture: iced::widget::image::Handle::from_rgba(64, 64, rgba),
        }
    }

    fn update(&mut self, msg: Msg) {
        match msg {
            Msg::OpenMenu(at) => self.menu = Some(sample_menu().at(at)),
            Msg::Menu(m) => {
                if let Some(menu) = &mut self.menu {
                    match menu.update(m) {
                        Outcome::Stay => {}
                        Outcome::Close => self.menu = None,
                        Outcome::Pick(a) => {
                            self.menu = None;
                            self.picked.push(a);
                        }
                    }
                }
            }
            Msg::OpenDialog => self.dialog = true,
            Msg::CloseDialog => self.dialog = false,
            Msg::AskLeave => self.confirm = Some(Confirm::new("Leave 'Book Club'?", "You can join again with an invite.", "Leave Server", Act::Leave).danger()),
            Msg::Confirmed(a) => {
                self.confirm = None;
                self.picked.push(a);
            }
            Msg::CancelConfirm => self.confirm = None,
            Msg::Toast(t) => {
                if let Some(a) = self.toasts.update(t) {
                    self.picked.push(a);
                }
            }
            Msg::Popover(open) => self.popover = open,
            Msg::Switch(v) => self.switch = v,
            Msg::Check(v) => self.check = v,
            Msg::Radio(v) => self.radio = Some(v),
            Msg::Slide(v) => self.slide = v,
            Msg::Input(v) => self.input = v,
            Msg::Edit(a) => self.notes.perform(a),
            Msg::Noop => {}
        }
    }

    fn view(&self) -> Element<'_, Msg> {
        let icons = &self.kit.icons;
        let caption = |s: &str| atoms::overline(s);

        // ---- Atoms ----
        let buttons = row![
            atoms::btn("Primary", Some(Msg::OpenDialog), ButtonKind::Primary),
            atoms::btn("Secondary", Some(Msg::OpenDialog), ButtonKind::Secondary),
            atoms::btn("Outline", Some(Msg::OpenDialog), ButtonKind::Outline),
            atoms::btn("Ghost", Some(Msg::OpenDialog), ButtonKind::Ghost),
            atoms::btn("Leave", Some(Msg::AskLeave), ButtonKind::Danger),
            atoms::btn("Disabled", None, ButtonKind::Primary),
            atoms::btn("A link", Some(Msg::OpenDialog), ButtonKind::Link).padding(0),
            atoms::btn_icon(icons, Icon::Copy, "With icon", Some(Msg::Noop), ButtonKind::Outline),
            atoms::tip(atoms::icon_button(icons, Icon::Settings, Some(Msg::OpenDialog), ButtonKind::Icon), "Settings", TipPosition::Bottom),
            atoms::icon_button(icons, Icon::Plus, Some(Msg::Noop), ButtonKind::Ghost),
        ]
        .spacing(tokens::S2)
        .align_y(Alignment::Center);

        let pills = row![
            button(text("Online").size(tokens::FS_UI).font(fonts::MEDIUM)).padding([8.0, 12.0]).on_press(Msg::Radio(0)).style(style::button::tab(true)),
            button(row![text("Pending").size(tokens::FS_UI).font(fonts::MEDIUM), atoms::pill("3", Pill::Accent)].spacing(tokens::S2).align_y(Alignment::Center))
                .padding([8.0, 12.0])
                .on_press(Msg::Radio(1))
                .style(style::button::tab(false)),
            Space::new().width(tokens::S4),
            atoms::pill("12", Pill::Count),
            atoms::pill("Verified", Pill::Success),
            atoms::pill("Relay host", Pill::Neutral),
            atoms::pill("Pending", Pill::Warn),
            atoms::pill("Muted", Pill::Danger),
            atoms::pill("New", Pill::AccentTint),
        ]
        .spacing(tokens::S2)
        .align_y(Alignment::Center);

        let controls = row![
            atoms::input("Message #general", &self.input).on_input(Msg::Input).width(280).id("base-input"),
            atoms::toggle(self.switch).on_toggle(Msg::Switch),
            atoms::checkbox(self.check).label("Strip photo details").on_toggle(Msg::Check),
            atoms::field_checkbox(!self.check).on_toggle(|v| Msg::Check(!v)),
            atoms::radio("Everyone", 0u8, self.radio, Msg::Radio),
            atoms::radio("Friends", 1u8, self.radio, Msg::Radio),
            container(atoms::slider(0.0..=100.0, self.slide, Msg::Slide)).width(140),
            container(atoms::progress(self.slide / 100.0)).width(120),
        ]
        .spacing(tokens::S4)
        .align_y(Alignment::Center);

        let type_scale = row![
            atoms::title("Title"),
            atoms::heading("Heading"),
            atoms::body("Body text"),
            atoms::muted("Muted text"),
            atoms::body_lg("Large text"),
            atoms::muted_lg("Large muted"),
            atoms::overline("Overline"),
            atoms::mono("mono 0x1f"),
        ]
        .spacing(tokens::S5)
        .align_y(Alignment::Center);

        // `label` on each step of the scale, then each weight and tone; and the kit's surfaces.
        let labels = {
            use atoms::{label, Scale, Tone, Typeset, Weight};
            let scales = [Scale::Tiny, Scale::Meta, Scale::Caption, Scale::Sm, Scale::Ui, Scale::Body, Scale::Head, Scale::Title];
            let weights = [Weight::Regular, Weight::Medium, Weight::Semibold, Weight::Bold, Weight::Mono];
            let tones = [Tone::Body, Tone::Strong, Tone::Muted, Tone::Faint, Tone::Accent, Tone::Danger, Tone::Success, Tone::Warn, Tone::Link];
            column![
                row(scales.map(|s| label(format!("{s:?}"), s).into())).spacing(tokens::S4).align_y(Alignment::Center),
                row(weights.map(|w| label(format!("{w:?}"), Scale::Ui).weight(w).into())).spacing(tokens::S4),
                row(tones.map(|t| label(format!("{t:?}"), Scale::Ui).tone(t).into())).spacing(tokens::S4),
            ]
            .spacing(tokens::S3)
        };
        let surfaces = {
            use atoms::{surface, Surface};
            let looks = [("Card", Surface::Card), ("Panel", Surface::Panel), ("Raised", Surface::Raised), ("Sunken", Surface::Sunken), ("Band", Surface::Band), ("Danger note", Surface::DangerNote)];
            row(looks.map(|(name, look)| surface(atoms::body(name), look).padding(tokens::S3).into())).spacing(tokens::S4)
        };

        let avatars = row![
            Avatar::new("alice", "Alice Liddell").size(AvatarSize::Xs),
            Avatar::new("bob", "Bob").size(AvatarSize::Sm).presence(Some(Presence::Online)),
            Avatar::new("carol", "Carol Danvers").presence(Some(Presence::Idle)),
            Avatar::new("dave", "Dave").size(AvatarSize::Lg).presence(Some(Presence::Dnd)),
            Avatar::new("eve", "Eve Online").size(AvatarSize::Lg).picture(Some(&self.picture)).presence(Some(Presence::Offline)),
            Avatar::new("frank", "Frank Ocean").size(AvatarSize::Xl).presence(Some(Presence::Online)).speaking(true),
            Avatar::new("gina", "Gina").size(AvatarSize::Xl).picture(Some(&self.picture)),
            row([Presence::Online, Presence::Idle, Presence::Dnd, Presence::Offline].map(|p| atoms::presence_dot(p, 10.0, 3.0, None))).spacing(tokens::S2),
        ]
        .spacing(tokens::S4)
        .align_y(Alignment::Center);

        let glyphs = row(Icon::ALL.iter().take(36).map(|i| icons.themed(*i, 20.0, |p| p.text).into())).spacing(tokens::S2);
        let area = container(atoms::text_area(&self.notes).on_action(Msg::Edit)).width(420);
        // Batch A: call controls, buttons of any size, status tags, labels over video, the rail select, the long bar.
        let calls = row![
            atoms::round_button(icons, Icon::Mic, Some(Msg::Noop), atoms::Round::Plain { pressed: false }, 56.0, 56.0),
            atoms::round_button(icons, Icon::MicOff, Some(Msg::Noop), atoms::Round::Plain { pressed: true }, 56.0, 56.0),
            atoms::round_button(icons, Icon::Monitor, None, atoms::Round::Plain { pressed: false }, 56.0, 56.0),
            atoms::round_button(icons, Icon::PhoneOff, Some(Msg::Noop), atoms::Round::Danger, 72.0, 56.0),
            atoms::round_button(icons, Icon::Phone, Some(Msg::Noop), atoms::Round::Accept, 56.0, 56.0),
            atoms::round_button(icons, Icon::PhoneOff, Some(Msg::Noop), atoms::Round::Decline, 56.0, 56.0),
            container(row![
                atoms::overlay_button(icons, Icon::Maximize, Msg::Noop),
                atoms::badge(text("Maya").size(tokens::FS_CAPTION), atoms::Badge::Overlay),
                atoms::badge(text("Only you can see this").size(tokens::FS_META), atoms::Badge::Caption),
                atoms::live_badge(),
            ]
            .spacing(tokens::S2)
            .align_y(Alignment::Center))
            .padding(tokens::S3)
            .style(style::container::media(tokens::R2)),
            atoms::button_with(text("Join").size(tokens::FS_UI).font(fonts::SEMIBOLD), ButtonKind::Success).padding([6.0, tokens::S4]).on_press(Msg::Noop),
            atoms::button_with(text("On my way!").size(tokens::FS_UI), ButtonKind::Chip).padding([6.0, tokens::S3]).on_press(Msg::Noop),
        ]
        .spacing(tokens::S3)
        .align_y(Alignment::Center);
        let tags = row![
            atoms::tag(Some(icons.themed(Icon::Lock, 12.0, |p| p.success_text).into()), "End-to-end encrypted", Pill::Success, atoms::TagSize::Md),
            atoms::tag(None, "Direct call", Pill::Muted, atoms::TagSize::Lg),
            atoms::tag(Some(icons.themed(Icon::Check, 14.0, |p| p.success_text).into()), "Approved", Pill::Success, atoms::TagSize::Sm),
            atoms::tag(None, "Waiting", Pill::Rail, atoms::TagSize::Sm),
            container(atoms::select(vec!["System default".to_string(), "USB microphone".into()], Some("System default".to_string()), |_| Msg::Noop).style(style::select::rail)).width(220),
            container(atoms::progress_lg(0.4)).width(160),
        ]
        .spacing(tokens::S3)
        .align_y(Alignment::Center);

        // Batch D: the settings pages' controls (native checkbox and radio, the dropdown box, tiles, swatches, segments).
        let settings = row![
            atoms::btn("Remove", Some(Msg::Noop), ButtonKind::DangerOutline),
            atoms::btn_icon(icons, Icon::RefreshCw, "Refresh", Some(Msg::Noop), ButtonKind::Outline).compact(),
            atoms::btn("Pin", Some(Msg::Noop), ButtonKind::Outline).compact(),
            atoms::checkbox(self.check).native().on_toggle(Msg::Check),
            atoms::radio("", 1u8, self.radio, Msg::Radio).native(),
            atoms::dropdown_box(icons, "Standard", Msg::Noop, Length::Shrink),
            atoms::segment("1 of 2", false, Msg::Noop),
            atoms::segment("2 of 2", true, Msg::Noop),
            atoms::tile(icons.themed(Icon::Ban, tokens::ICON, |p| p.muted), true).width(80).height(80).on_press(Msg::Noop),
            atoms::tile(icons.themed(Icon::Upload, tokens::ICON, |p| p.muted), false).width(80).height(80).on_press(Msg::Noop),
            atoms::swatch(atoms::gradient(palette::hex_color(0xff4f00), palette::hex_color(0x4f8cff)), atoms::SwatchEdge::Choice { selected: true }, 6.0)
                .width(80)
                .height(46)
                .on_press(Msg::Noop),
            atoms::swatch(palette::hex_color(0x4f8cff), atoms::SwatchEdge::Ring { selected: true }, 6.0).width(28).height(28).on_press(Msg::Noop),
            atoms::swatch_box::<Msg>(Some(palette::hex_color(0xd93f00)), atoms::SwatchEdge::Field, tokens::R1).width(64).height(36),
        ]
        .spacing(tokens::S3)
        .align_y(Alignment::Center);

        // Batch E: the shell's and the files pages' atoms (owl, edge mark, small, large and choice buttons, glyph buttons,
        // toggle chip, tall pill, route tag, file tiles, the field select).
        let shell = row![
            atoms::owl(tokens::ICON_LG, |p| p.brand),
            atoms::unread_mark(8.0),
            atoms::unread_mark(40.0),
            atoms::btn_sm("Jump", Some(Msg::Noop), ButtonKind::Secondary),
            atoms::btn_sm("Remove", Some(Msg::Noop), ButtonKind::Ghost),
            atoms::btn_lg("Download · 2 MB", Some(Msg::Noop), ButtonKind::Primary),
            atoms::btn_choice("1 GB", true, Some(Msg::Noop), 32.0),
            atoms::btn_choice("Off", false, Some(Msg::Noop), 32.0),
            atoms::IconButton::new(icons, Icon::Settings, ButtonKind::Icon).glyph(icons, Icon::Settings, tokens::ICON, |p| p.text).on_press(Msg::Noop),
            atoms::IconButton::new(icons, Icon::Pause, ButtonKind::Round(atoms::Round::Sidebar)).glyph(icons, Icon::Pause, tokens::ICON_SM, |p| p.text).size(36.0).on_press(Msg::Noop),
            atoms::chip_button("pdf", true, Msg::Noop),
            atoms::chip_button("zip", false, Msg::Noop),
            atoms::pill_tall("2 active", Pill::AccentTint),
            atoms::route_tag("3 sources", |p| p.success_text),
            atoms::overline_compact("Direction"),
            atoms::muted_compact("Peer to peer, no server"),
            atoms::file_type_tile("MP4", atoms::TileSize::Tall),
            atoms::file_type_tile("PDF", atoms::TileSize::Wide),
            container(atoms::select(vec!["Everyone".to_string(), "Admins".into()], Some("Everyone".to_string()), |_| Msg::Noop)).width(180),
        ]
        .spacing(tokens::S3)
        .align_y(Alignment::Center);

        // Batch C: the people pages' buttons (Add Friend's toggle, a friend's round action, a banner's button, a
        // themed profile's buttons, the gate's choice card, a bare accent link).
        let people = row![
            atoms::button_with(text("Add Friend").size(tokens::FS_SM).font(fonts::SEMIBOLD), ButtonKind::Toggle { on: false }).padding([9.0, tokens::S4]).on_press(Msg::Noop),
            atoms::button_with(text("Add Friend").size(tokens::FS_SM).font(fonts::SEMIBOLD), ButtonKind::Toggle { on: true }).padding([9.0, tokens::S4]).on_press(Msg::Noop),
            atoms::button::IconButton::new(icons, Icon::MessageCircle, ButtonKind::Round(atoms::Round::Sidebar)).glyph(icons, Icon::MessageCircle, 18.0, |p| p.text).size(36.0).on_press(Msg::Noop),
            container(atoms::button::IconButton::new(icons, Icon::Ellipsis, ButtonKind::Round(atoms::Round::Banner)).glyph(icons, Icon::Ellipsis, 16.0, |_| palette::THEMED_TEXT).on_press(Msg::Noop))
                .padding(tokens::S2)
                .style(style::container::patch(|p| p.accent, tokens::R2)),
            container(
                row![
                    atoms::button_with(text("Message").size(tokens::FS_UI).font(fonts::SEMIBOLD), ButtonKind::Shade).padding([8.0, 14.0]).on_press(Msg::Noop),
                    atoms::button_with(text("Cancel").size(tokens::FS_UI).color(palette::THEMED_TEXT), ButtonKind::ShadeGhost).padding([8.0, tokens::S3]).on_press(Msg::Noop),
                    atoms::button_with(text("2 Mutual Servers").size(tokens::FS_CAPTION), ButtonKind::Quiet { themed: true }).padding(0).on_press(Msg::Noop),
                ]
                .spacing(tokens::S2)
                .align_y(Alignment::Center)
            )
            .padding(tokens::S2)
            .style(style::container::fixed(style::container::profile_card(
                self.kit.palette(),
                Some((palette::hex_color(0x5b3fd1), palette::hex_color(0x2a1a6e), palette::hex_color(0x7b61ff))),
                iced::Shadow::default()
            ))),
            atoms::button_with(text("Restore from a recovery phrase").size(tokens::FS_BODY), ButtonKind::TextAccent).padding(0).on_press(Msg::Noop),
        ]
        .spacing(tokens::S3)
        .align_y(Alignment::Center);
        let choice = container(
            atoms::button_with(column![atoms::body("Use the installed profile"), atoms::muted("Opens the profile of the installed Dissent.")].spacing(tokens::S1), ButtonKind::Choice)
                .width(Length::Fill)
                .padding(tokens::S4)
                .on_press(Msg::Noop),
        )
        .width(360);
        let face = |seed: &'static str, name: &'static str| Avatar::new(seed, name).presence(Some(Presence::Online));
        let list_rows = column![
            molecules::ListRow::new(face("maya", "Maya"), text("Maya").size(tokens::FS_UI).font(fonts::MEDIUM), ButtonKind::Item { hovered: false, flat: false })
                .trail(atoms::pill("Admin", Pill::AccentTint))
                .height(tokens::ROW_MEMBER)
                .on_press(Msg::Noop),
            molecules::ListRow::new(
                face("jonas", "Jonas"),
                molecules::ListRow::two_line(text("Jonas").size(tokens::FS_BODY).font(fonts::SEMIBOLD).style(style::text::strong), atoms::muted("Hovered elsewhere").size(tokens::FS_META), 0.0),
                ButtonKind::Item { hovered: true, flat: true },
            )
            .height(56.0)
            .on_press(Msg::Noop),
            molecules::ListRow::new(face("omar", "Omar"), atoms::muted("Selected row"), ButtonKind::Row { selected: true }).padding([6.0, tokens::S2]).on_press(Msg::Noop),
            molecules::ListRow::new(face("leila", "Leila"), atoms::body("A tile"), ButtonKind::Tile).height(40.0).padding(tokens::S2).on_press(Msg::Noop),
        ]
        .spacing(tokens::S1)
        .width(360);
        let tabs = row![
            molecules::tab("Online", None, true, Msg::Noop),
            molecules::tab("All", None, false, Msg::Noop),
            molecules::tab("Pending", Some("2".into()), false, Msg::Noop),
        ]
        .spacing(tokens::S2);
        let titled = container(organisms::right_card(
            organisms::titled_card("Members — 2".into(), atoms::muted("The card's body").into(), Some(container(atoms::btn("Leave group", Some(Msg::Noop), ButtonKind::DangerOutline)).padding(tokens::S4).into())),
            tokens::RIGHT_W,
        ))
        .height(220);

        // ---- Molecules ----
        let fields = row![
            container(molecules::form_field("Channel name", atoms::input("general", ""), Help::Hint("Lowercase, no spaces."))).width(260),
            container(molecules::form_field("Invite code", atoms::input("", "dsu1-bad"), Help::Error("That code has expired."))).width(260),
            molecules::search_field(icons, "Search", "", |_| Msg::Noop),
        ]
        .spacing(tokens::S4)
        .align_y(Alignment::Start);
        let notes = row![
            container(molecules::callout(icons, CalloutKind::Info, "Your recovery phrase never leaves this device.")).width(360),
            container(molecules::callout(icons, CalloutKind::Warn, "Anyone with this phrase can take over the account.")).width(360),
            container(molecules::callout(icons, CalloutKind::Safety, "Approve only when you have heard from them yourself.")).width(360),
        ]
        .spacing(tokens::S4);
        let copy = container(molecules::copy_field(icons, "dissent://invite/abc123", Msg::Noop)).width(480);
        let bullets = container(molecules::bullet_list(
            vec![atoms::body("Match the dialogs to the shipped design").into(), atoms::body("Add the update dialog").into()],
            20.0,
        ))
        .width(420);
        let heads = column![
            molecules::section_header("Text channels", false, Some(atoms::icon_button(icons, Icon::Plus, Some(Msg::Noop), ButtonKind::Ghost).into())),
            molecules::section_header("Direct Messages", true, None),
        ]
        .width(260);
        let base_row = MenuRow { label: "Copy Message Link", sub: None, icon: Some(Icon::Link), presence: None, danger: false, disabled: false, highlighted: false, submenu: false, mark: Mark::None };
        let menu_rows = organisms::popover::card(
            column![
                molecules::menu_header("Menu rows"),
                base_row.view(icons, Msg::Noop, Msg::Noop),
                MenuRow { label: "Highlighted Row", highlighted: true, icon: Some(Icon::Check), ..base_row }.view(icons, Msg::Noop, Msg::Noop),
                MenuRow { label: "Status", sub: Some("Online"), icon: None, presence: Some(Presence::Online), submenu: true, ..base_row }.view(icons, Msg::Noop, Msg::Noop),
                molecules::menu_separator(),
                MenuRow { label: "Show Pictures", icon: None, mark: Mark::Check(true), ..base_row }.view(icons, Msg::Noop, Msg::Noop),
                MenuRow { label: "Compact Mode", icon: None, mark: Mark::Radio(true), ..base_row }.view(icons, Msg::Noop, Msg::Noop),
                MenuRow { label: "Delete Message", icon: Some(Icon::Trash2), danger: true, ..base_row }.view(icons, Msg::Noop, Msg::Noop),
                MenuRow { label: "Pin (no rights)", icon: Some(Icon::Pin), disabled: true, ..base_row }.view(icons, Msg::Noop, Msg::Noop),
            ]
            .width(tokens::MENU_W - 2.0 * tokens::S3),
        );
        let setting_rows = column![
            molecules::check_row("Play sounds", self.check, Some(Msg::Check)),
            molecules::check_row("Ringtone (disabled)", false, None::<fn(bool) -> Msg>),
            molecules::radio_row("Dark", 0u8, self.radio, Msg::Radio),
            molecules::radio_row_with("Studio", "No processing, for a good microphone.", 1u8, self.radio, Msg::Radio),
            molecules::NavRow::new("Voice & Video", Msg::Noop).lead(icons.themed(Icon::Mic, tokens::ICON_SM, |p| p.text_strong)).selected(true).height(36.0).padding([0.0, 10.0]),
            molecules::NavRow::new("Members", Msg::Noop),
            molecules::NavRow::new("Delete Channel", Msg::Noop).danger(),
            molecules::banner(molecules::BannerKind::Notice, "Careful — you have unsaved changes!", vec![atoms::btn("Save Changes", Some(Msg::Noop), ButtonKind::Primary).into()]),
        ]
        .spacing(tokens::S1)
        .width(420);
        // Batch E: the shell's molecules (group picture, split button, error strip, collapsible header, find trigger,
        // count tabs).
        let faces = |a: &'static str, b: &'static str| [Some(molecules::Face { seed: a, name: a, picture: None }), Some(molecules::Face { seed: b, name: b, picture: None })];
        let shell_molecules = row![
            molecules::avatar_group(faces("Ana", "Ben"), false, |p| p.chat),
            molecules::avatar_group(faces("Cy", "Dee"), true, |p| p.chat),
            molecules::split_button(atoms::tip(molecules::split_main(icons, Icon::Mic, false, Some(Msg::Noop)), "Mute", TipPosition::Top), molecules::split_options(icons, Msg::Noop)),
            molecules::split_button(molecules::split_main(icons, Icon::MicOff, true, Some(Msg::Noop)), molecules::split_options(icons, Msg::Noop)),
            molecules::split_button(molecules::split_main(icons, Icon::Headphones, false, None), molecules::split_options(icons, Msg::Noop)),
            container(molecules::search_button("Find or start a conversation", Msg::Noop)).width(234),
            container(molecules::collapsible_header(icons, "Text channels", false, Msg::Noop, Some(atoms::icon_button(icons, Icon::Plus, Some(Msg::Noop), ButtonKind::Ghost).into()))).width(234),
            molecules::count_tab("Active", 2, true, Msg::Noop),
            molecules::count_tab("Done", 14, false, Msg::Noop),
        ]
        .spacing(tokens::S3)
        .align_y(Alignment::Center);
        let strip = container(molecules::banner(molecules::BannerKind::Error, "Could not read the folder.", vec![atoms::btn_sm("Dismiss", Some(Msg::Noop), ButtonKind::Ghost).into()])).width(480).style(style::container::card);

        let cards = column![
            molecules::toast_card(icons, ToastKind::Info, "Saved to Downloads", vec![("Open", Msg::Noop)]),
            molecules::toast_card(icons, ToastKind::Error, "Upload failed", vec![]),
            molecules::empty_state(icons, Icon::MessageSquare, "No messages yet", "Say hello to start the conversation."),
        ]
        .spacing(tokens::S2)
        .width(360);

        // ---- Organisms ----
        let target = container(atoms::body("Right-click me for the server menu"))
            .padding(tokens::S4)
            .width(Length::Fill)
            .style(style::container::card);
        let context = menu::context(target, self.menu.as_ref(), icons, Msg::OpenMenu, Msg::Menu);
        let pinned = organisms::popover(
            atoms::btn_icon(icons, Icon::Pin, "Pinned", Some(Msg::Popover(!self.popover)), ButtonKind::Secondary),
            self.popover.then(|| {
                organisms::popover::card(column![atoms::body("Pinned messages").font(fonts::BOLD).style(style::text::strong), atoms::muted("Meeting moved to Thursday"),].spacing(tokens::S1).width(240))
            }),
            Placement::BELOW,
            Msg::Popover(false),
        );
        let bar = container(organisms::header_bar(atoms::heading("Header bar").into(), Some(atoms::icon_button(icons, Icon::Search, Some(Msg::Noop), ButtonKind::Icon).into())))
            .style(style::container::card);
        let card = organisms::card(atoms::muted("A card: panel fill, border, 16 px padding."));
        // Batch E: the rail's slots (open, unread with a count, the divider, a server, Add a Server).
        let rail_items = row![
            organisms::rail::item(organisms::rail::home(atoms::owl(tokens::ICON_LG, |p| p.on_accent), true, Msg::Noop), true, false, Some("3".into())),
            organisms::rail::item(organisms::rail::face(Avatar::new("bob", "Bob").size(AvatarSize::Lg), Msg::Noop), false, true, Some("12".into())),
            organisms::rail::divider(),
            organisms::rail::item(organisms::rail::server_face("book-club", "Book Club", None, false), false, true, None),
            organisms::rail::item(organisms::rail::server_face("makers", "Riverside Makers", None, true), false, false, None),
            organisms::rail::item(organisms::rail::more("+2".into(), Msg::Noop), false, false, None),
            organisms::rail::item(organisms::rail::add(icons, Msg::Noop), false, false, None),
        ]
        .spacing(tokens::S2)
        .align_y(Alignment::Center);
        let rail_items = container(rail_items).style(style::container::fill_of(|p| p.rail));

        // Chat and dialogs: tags, dots, server icons, the transfer bar and the chat's own button kinds.
        let chat: iced::widget::Row<'_, Msg> = row![
            atoms::chip("🎮  Gaming"),
            atoms::Chip::new("notes.pdf").icon(icons, Icon::FileText).detail("1.2 MB").removable(icons, Msg::Noop),
            atoms::Chip::new("huge.iso").icon(icons, Icon::File).detail("over 100 MB").danger(true).removable(icons, Msg::Noop),
            atoms::file_type_tile("PDF", atoms::TileSize::Tag { danger: false }),
            atoms::file_type_tile("EXE", atoms::TileSize::Tag { danger: true }),
            atoms::dot(8.0, |p| p.success),
            atoms::dot(8.0, |p| p.offline),
            atoms::ServerAvatar::new("dissent-hq", "Dissent HQ"),
            container(atoms::ServerAvatar::new("dissent-hq", "Dissent HQ").size(72.0, 20.0, 24.0).ring(4.0, |p| p.panel)).style(style::container::fill_of(|p| p.chat)),
            container(atoms::progress_transfer(0.4, atoms::BarTone::Active)).width(120),
            container(atoms::progress_transfer(0.4, atoms::BarTone::Quiet)).width(120),
            container(atoms::progress_transfer(0.4, atoms::BarTone::Warn)).width(120),
            atoms::button_with(row![text("👍").size(15), text("3").size(13).font(fonts::MEDIUM)].spacing(6), ButtonKind::Reaction { mine: true }).padding([0, 8]).height(24).on_press(Msg::Noop),
            atoms::button_with(row![text("🎉").size(15), text("1").size(13).font(fonts::MEDIUM)].spacing(6), ButtonKind::Reaction { mine: false }).padding([0, 8]).height(24).on_press(Msg::Noop),
            atoms::IconButton::new(icons, Icon::Pin, ButtonKind::IconToggle { on: true }).glyph(icons, Icon::Pin, 20.0, |p| p.text_strong).on_press(Msg::Noop),
            atoms::IconButton::new(icons, Icon::SendHorizontal, ButtonKind::AccentIcon).glyph_ink(icons, Icon::SendHorizontal, 24.0).on_press(Msg::Noop),
            atoms::IconButton::new(icons, Icon::Download, ButtonKind::Round(atoms::Round::Download)).glyph(icons, Icon::Download, 18.0, |p| p.success).on_press(Msg::Noop),
        ]
        .spacing(tokens::S3)
        .align_y(Alignment::Center);
        let chat_molecules: iced::widget::Row<'_, Msg> = row![
            container(molecules::labelled_rule("Today", self.kit.palette().muted, self.kit.palette().border_strong)).width(360),
            container(molecules::callout(icons, CalloutKind::Danger, "This link says one site but goes to another.")).width(360),
            container(molecules::read_only_box(atoms::mono("https://example.com/page"), molecules::ReadOnly::Value)).width(280),
            container(molecules::bullet_list_with(vec![atoms::body("No servers").into(), atoms::body("Your key is you").into()], 20.0, molecules::Bullets { color: |p| p.text, size: 5.0, inset: 6.0, gap: tokens::S1 })).width(200),
        ]
        .spacing(tokens::S6)
        .align_y(Alignment::Center);

        // A transfer in each state it can be in, and the state strips (a call alone, a call that ended).
        let transfer = |v: Option<f32>, tone: atoms::BarTone, pct: &str, detail: &str| -> Element<'_, Msg> { container(molecules::transfer_progress(v, tone, pct, detail)).width(300).into() };
        let transfers = row![
            column![
                transfer(Some(0.42), atoms::BarTone::Active, "42%", "4.1 MB of 9.8 MB · 1.2 MB/s · 5 s left"),
                transfer(Some(1.0), atoms::BarTone::Active, "100%", "9.8 MB of 9.8 MB · 1.2 MB/s · a few seconds left"),
                transfer(Some(0.0), atoms::BarTone::Active, "", "Looking for a device that has it"),
            ]
            .spacing(tokens::S3),
            column![
                transfer(Some(0.61), atoms::BarTone::Warn, "61%", "Stalled: no data for 42 s. Waiting for the sender to come back"),
                transfer(Some(0.3), atoms::BarTone::Quiet, "30%", "Paused · 2.9 MB of 9.8 MB"),
            ]
            .spacing(tokens::S3),
            column![
                transfer(None, atoms::BarTone::Danger, "", "Download failed. Could not reach a device that has this file."),
                transfer(None, atoms::BarTone::Success, "", "Done 9.8 MB"),
            ]
            .spacing(tokens::S3),
        ]
        .spacing(tokens::S6)
        .align_y(Alignment::Start);
        let strips = column![
            container(molecules::notice_strip(icons, Icon::User, molecules::NoticeTone::Info, "Ana left the call", Some("The call ends in 2:41 unless they come back"), vec![])).width(520),
            container(molecules::notice_strip(
                icons,
                Icon::PhoneOff,
                molecules::NoticeTone::Warn,
                "Call dropped",
                Some("The connection was lost. Check your network, then try again. · Lasted 12:04"),
                vec![atoms::btn_sm("Call back", Some(Msg::Noop), ButtonKind::Primary).into(), atoms::btn_sm("Dismiss", Some(Msg::Noop), ButtonKind::Ghost).into()],
            ))
            .width(520),
        ]
        .spacing(tokens::S3);

        let page = column![
            atoms::title("Dissent UI kit"),
            atoms::muted("Atoms, molecules and organisms (docs/design/21-atomic-ui.md)"),
            buttons,
            row![context, pinned].spacing(tokens::S4).align_y(Alignment::Center),
            caption("Atoms"),
            pills,
            controls,
            type_scale,
            labels,
            surfaces,
            atoms::separator(),
            avatars,
            glyphs,
            area,
            calls,
            tags,
            settings,
            shell,
            people,
            choice,
            chat,
            caption("Molecules"),
            fields,
            notes,
            copy,
            bullets,
            row![heads, menu_rows, cards].spacing(tokens::S6).align_y(Alignment::Start),
            setting_rows,
            shell_molecules,
            strip,
            row![list_rows, tabs].spacing(tokens::S6).align_y(Alignment::Start),
            chat_molecules,
            transfers,
            strips,
            caption("Organisms"),
            titled,
            bar,
            card,
            rail_items,
        ]
        .spacing(tokens::S5)
        .padding(tokens::S6);

        let app = container(atoms::scroll(page).height(Length::Fill)).width(Length::Fill).height(Length::Fill).style(|theme| {
            let p = palette::Palette::of(theme);
            style::container::surface(p, p.chat)
        });
        let app = iced::widget::stack![app, self.toasts.view(icons, Msg::Toast)];

        let mut layers = Vec::new();
        if self.dialog {
            let content = organisms::dialog("Create Channel")
                .description("Text channels hold messages; voice channels hold calls.")
                .close(icons, Msg::CloseDialog)
                .push(atoms::input("new-channel", &self.input).on_input(Msg::Input).id("dialog-a"))
                .push(atoms::input("topic", &self.input).on_input(Msg::Input).id("dialog-b"))
                .action(atoms::btn("Cancel", Some(Msg::CloseDialog), ButtonKind::Ghost))
                .action(atoms::btn("Create Channel", Some(Msg::CloseDialog), ButtonKind::Primary));
            layers.push(Layer::new(content, Some(Msg::CloseDialog)));
        }
        if let Some(confirm) = &self.confirm {
            layers.push(confirm.layer(Msg::Confirmed, Msg::CancelConfirm));
        }
        templates::host(app, layers)
    }
}

const SIZE: Size = Size { width: 1100.0, height: 720.0 };

fn sim(g: &Gallery) -> Simulator<'_, Msg> {
    sim_at(g, SIZE)
}

/// The whole page at once, for the screenshot.
const TALL: Size = Size { width: 1100.0, height: 1900.0 };

fn sim_at(g: &Gallery, size: Size) -> Simulator<'_, Msg> {
    let settings = iced::Settings { fonts: fonts::ALL.iter().map(|f| std::borrow::Cow::Borrowed(*f)).collect(), default_font: fonts::SANS, ..Default::default() };
    Simulator::with_size(settings, size, g.view())
}

/// Runs `act` on a fresh simulator of the current view, then applies the messages it produced.
fn step(g: &mut Gallery, act: impl FnOnce(&mut Simulator<'_, Msg>)) -> Vec<Msg> {
    let messages: Vec<Msg> = {
        let mut ui = sim(g);
        act(&mut ui);
        ui.into_messages().collect()
    };
    for m in messages.clone() {
        g.update(m);
    }
    messages
}

fn shows(g: &Gallery, label: &str) -> bool {
    sim(g).find(label).is_ok()
}

fn center_of(g: &Gallery, label: &str) -> Point {
    sim(g).find(label).unwrap_or_else(|e| panic!("{label:?}: {e:?}")).bounds().center()
}

fn press(button: mouse::Button) -> [Event; 2] {
    [Event::Mouse(mouse::Event::ButtonPressed(button)), Event::Mouse(mouse::Event::ButtonReleased(button))]
}

fn key(named: keyboard::key::Named) -> keyboard::Key {
    keyboard::Key::Named(named)
}

#[test]
fn a_dialog_opens_and_closes_on_escape_the_close_button_and_a_click_outside() {
    let mut g = Gallery::new(Mode::Dark);
    assert!(!shows(&g, "Create Channel"));
    let outside = center_of(&g, "Secondary");
    step(&mut g, |ui| {
        ui.click("Primary").expect("the button");
    });
    assert!(g.dialog && shows(&g, "Create Channel") && shows(&g, "Text channels hold messages; voice channels hold calls."));

    // While it is open the app below takes no clicks, and is out of reach of selectors too.
    assert!(!shows(&g, "Secondary"));
    let got = step(&mut g, |ui| {
        ui.point_at(outside);
        ui.simulate(press(mouse::Button::Left));
    });
    assert!(got.iter().all(|m| matches!(m, Msg::CloseDialog)), "only the dim layer answers: {got:?}");
    assert!(!g.dialog, "a click outside the box closes it");

    g.dialog = true;
    step(&mut g, |ui| {
        ui.tap_key(key(keyboard::key::Named::Escape));
    });
    assert!(!g.dialog, "Escape closes it");
    assert!(!shows(&g, "Text channels hold messages; voice channels hold calls."));

    g.dialog = true;
    let got = step(&mut g, |ui| {
        ui.click("Cancel").expect("cancel");
    });
    assert!(matches!(got.as_slice(), [Msg::CloseDialog]) && !g.dialog);
}

#[test]
fn tab_keeps_focus_inside_the_dialog() {
    use iced_test::selector;
    let mut g = Gallery::new(Mode::Dark);
    g.dialog = true;
    let mut ui = sim(&g);
    let a = ui.find(selector::id("dialog-a")).expect("first field").bounds();
    let b = ui.find(selector::id("dialog-b")).expect("second field").bounds();
    assert!(ui.find(selector::id("base-input")).is_err(), "the app's field is out of reach under the dialog");
    let mut seen = Vec::new();
    for _ in 0..4 {
        ui.tap_key(key(keyboard::key::Named::Tab));
        seen.push(ui.find(selector::is_focused()).expect("something has focus").bounds());
    }
    assert_eq!(seen, vec![a, b, a, b], "Tab goes round the dialog's two fields");
}

#[test]
fn a_confirm_dialog_confirms_or_cancels() {
    let mut g = Gallery::new(Mode::Dark);
    step(&mut g, |ui| {
        ui.click("Leave").expect("leave");
    });
    assert!(shows(&g, "Leave 'Book Club'?"));
    step(&mut g, |ui| {
        ui.click("Leave Server").expect("confirm");
    });
    assert_eq!((g.confirm.is_none(), g.picked.as_slice()), (true, &[Act::Leave][..]));
    step(&mut g, |ui| {
        ui.click("Leave").expect("leave");
    });
    step(&mut g, |ui| {
        ui.click("Cancel").expect("cancel");
    });
    assert!(g.confirm.is_none() && g.picked.len() == 1);
}

#[test]
fn a_context_menu_opens_at_the_right_click_runs_a_submenu_item_and_closes() {
    let mut g = Gallery::new(Mode::Dark);
    let at = center_of(&g, "Right-click me for the server menu");
    let got = step(&mut g, |ui| {
        ui.point_at(at);
        ui.simulate(press(mouse::Button::Right));
    });
    assert!(matches!(got.first(), Some(Msg::OpenMenu(_))), "{got:?}");
    assert!(shows(&g, "Mark As Read") && shows(&g, "Leave Server"));
    let row = center_of(&g, "Mark As Read");
    let last = center_of(&g, "Leave Server");
    assert!(row.x > at.x && row.x - at.x < 264.0, "the menu's left edge is at the click: {row:?} {at:?}");
    assert!(row.y > at.y || last.y < at.y, "it opens down from the click, or up when the window is too short below");

    // Keys: Down lands on the first enabled row, Down again skips the disabled one and the separator.
    step(&mut g, |ui| {
        ui.tap_key(key(keyboard::key::Named::ArrowDown));
        ui.tap_key(key(keyboard::key::Named::ArrowDown));
    });
    assert_eq!(g.menu.as_ref().and_then(|m| m.highlighted(0)), Some(4));
    step(&mut g, |ui| {
        ui.tap_key(key(keyboard::key::Named::ArrowRight));
    });
    assert!(shows(&g, "For 15 Minutes"), "Right opens the submenu");
    let sub = center_of(&g, "For 1 Hour");
    assert!(sub.x > row.x + 100.0, "the submenu opens beside the menu");
    step(&mut g, |ui| {
        ui.click("For 1 Hour").expect("submenu row");
    });
    assert_eq!(g.picked, vec![Act::Mute(60)]);
    assert!(g.menu.is_none() && !shows(&g, "Mark As Read"), "picking closes the menu");

    // Escape and a click outside both close it.
    g.menu = Some(sample_menu());
    step(&mut g, |ui| {
        ui.tap_key(key(keyboard::key::Named::Escape));
    });
    assert!(g.menu.is_none());
    g.menu = Some(sample_menu());
    let got = step(&mut g, |ui| {
        ui.point_at(Point::new(1090.0, 10.0));
        ui.simulate(press(mouse::Button::Left));
    });
    assert!(g.menu.is_none() && matches!(got.as_slice(), [Msg::Menu(MenuMsg::Dismiss)]), "{got:?}");
}

#[test]
fn a_popover_opens_under_its_button_and_closes_on_a_click_outside() {
    let mut g = Gallery::new(Mode::Dark);
    step(&mut g, |ui| {
        ui.click("Pinned").expect("button");
    });
    assert!(shows(&g, "Meeting moved to Thursday"));
    let anchor = center_of(&g, "Pinned");
    assert!(center_of(&g, "Pinned messages").y > anchor.y, "below its button");
    step(&mut g, |ui| {
        ui.point_at(Point::new(10.0, 700.0));
        ui.simulate(press(mouse::Button::Left));
    });
    assert!(!g.popover && !shows(&g, "Meeting moved to Thursday"));
}

#[tokio::test]
async fn toasts_show_and_their_actions_reach_the_app() {
    let mut g = Gallery::new(Mode::Dark);
    let _ = g.toasts.push(ToastKind::Info, "Channel moved", vec![("Undo".into(), Act::Undo)]);
    let _ = g.toasts.push(ToastKind::Error, "Could not reach the relay", vec![]);
    assert!(shows(&g, "Channel moved") && shows(&g, "Could not reach the relay"));
    step(&mut g, |ui| {
        ui.click("Undo").expect("undo");
    });
    assert_eq!(g.picked, vec![Act::Undo]);
    assert!(!shows(&g, "Channel moved") && shows(&g, "Could not reach the relay"));
}

/// Renders the gallery, in both modes and with each overlay open, to PNGs in `target/ui-shots/atomic/` (or
/// `$DISSENT_UI_SHOTS`): `atoms-<mode>` is the whole page, the others the window with an overlay open.
#[tokio::test]
#[ignore = "writes screenshots: cargo test -p dissent-desktop-iced --lib gallery::screenshots -- --ignored"]
async fn screenshots() {
    let dir = std::env::var("DISSENT_UI_SHOTS")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/ui-shots/atomic"));
    std::fs::create_dir_all(&dir).expect("shot dir");
    for mode in [Mode::Dark, Mode::Light] {
        let name = |s: &str| dir.join(format!("{s}-{mode:?}").to_lowercase());
        let mut g = Gallery::new(mode);
        let _ = g.toasts.push(ToastKind::Info, "Channel moved to Voice", vec![("Undo".into(), Act::Undo)]);
        let _ = g.toasts.push(ToastKind::Error, "Could not reach the relay", vec![]);
        let theme = g.kit.theme.clone();
        let shot = |g: &Gallery, file: std::path::PathBuf, size: Size| {
            // The simulator names the file `<stem>-<renderer>.png` and never overwrites one that differs.
            let stem = file.file_name().unwrap().to_string_lossy().to_string();
            for old in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                let n = old.file_name().to_string_lossy().to_string();
                if n.starts_with(&format!("{stem}-")) && n.ends_with(".png") {
                    let _ = std::fs::remove_file(old.path());
                }
            }
            let mut ui = sim_at(g, size);
            ui.snapshot(&theme).expect("snapshot").matches_image(&file).expect("png written");
        };
        shot(&g, name("atoms"), TALL);

        let at = center_of(&g, "Right-click me for the server menu");
        step(&mut g, |ui| {
            ui.point_at(at);
            ui.simulate(press(mouse::Button::Right));
        });
        step(&mut g, |ui| {
            ui.tap_key(key(keyboard::key::Named::ArrowDown));
            ui.tap_key(key(keyboard::key::Named::ArrowDown));
            ui.tap_key(key(keyboard::key::Named::ArrowRight));
        });
        shot(&g, name("menu"), SIZE);
        g.menu = None;

        g.popover = true;
        shot(&g, name("popover"), SIZE);
        g.popover = false;

        g.dialog = true;
        shot(&g, name("dialog"), SIZE);
        g.dialog = false;
        g.update(Msg::AskLeave);
        shot(&g, name("confirm"), SIZE);
    }
}
