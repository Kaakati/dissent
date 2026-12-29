//! A page showing every part of the kit, driven in `iced_test`'s headless simulator: the tests open and close a
//! dialog, a context menu with a submenu, and a popover the way a user would. `screenshots` (ignored) renders the page
//! in both modes to PNGs in `$DISSENT_UI_SHOTS`.

use iced::widget::{button, checkbox, column, container, radio, row, slider, text, text_input, toggler, Space};
use iced::{keyboard, mouse, Alignment, Element, Event, Length, Point, Size};
use iced_test::simulator::Simulator;

use super::avatar::{Avatar, AvatarSize};
use super::icons::Icon;
use super::menu::{self, Entry, Item, Menu, MenuMsg, Outcome};
use super::modal::{self, Confirm, Layer};
use super::popover::{self, TipPosition};
use super::toast::{ToastKind, ToastMsg, Toasts};
use super::{fonts, palette, pill, scroll, separator, style, tokens, Kit, Mode, Pill, Placement};
use dissent_core::Presence;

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
        }
    }

    fn view(&self) -> Element<'_, Msg> {
        let icons = &self.kit.icons;
        let label = |s: &'static str| text(s).size(tokens::FS_SM).font(fonts::SEMIBOLD);
        let buttons = row![
            button(label("Primary")).padding([10.0, 20.0]).on_press(Msg::OpenDialog).style(style::button::primary),
            button(label("Secondary")).padding([10.0, 20.0]).on_press(Msg::OpenDialog).style(style::button::secondary),
            button(label("Outline")).padding([10.0, 20.0]).on_press(Msg::OpenDialog).style(style::button::outline),
            button(label("Ghost")).padding([10.0, 20.0]).on_press(Msg::OpenDialog).style(style::button::ghost),
            button(label("Leave")).padding([10.0, 20.0]).on_press(Msg::AskLeave).style(style::button::danger),
            button(label("Disabled")).padding([10.0, 20.0]).style(style::button::primary),
            button(label("A link")).padding(0).on_press(Msg::OpenDialog).style(style::button::link),
            popover::tip(
                button(icons.themed(Icon::Settings, 20.0, |p| p.muted)).padding(6).on_press(Msg::OpenDialog).style(style::button::icon),
                "Settings",
                TipPosition::Bottom,
            ),
        ]
        .spacing(tokens::S2)
        .align_y(Alignment::Center);

        let tabs = row![
            button(text("Online").size(tokens::FS_UI).font(fonts::MEDIUM)).padding([8.0, 12.0]).on_press(Msg::Radio(0)).style(style::button::tab(true)),
            button(row![text("Pending").size(tokens::FS_UI).font(fonts::MEDIUM), pill("3", Pill::Accent)].spacing(tokens::S2).align_y(Alignment::Center))
                .padding([8.0, 12.0])
                .on_press(Msg::Radio(1))
                .style(style::button::tab(false)),
            button(text("Blocked").size(tokens::FS_UI).font(fonts::MEDIUM)).padding([8.0, 12.0]).on_press(Msg::Radio(2)).style(style::button::tab(false)),
            Space::new().width(tokens::S4),
            pill("12", Pill::Count),
            pill("Verified", Pill::Success),
            pill("Relay host", Pill::Neutral),
            pill("Pending", Pill::Warn),
            pill("Muted", Pill::Danger),
        ]
        .spacing(tokens::S2)
        .align_y(Alignment::Center);

        let controls = row![
            text_input("Message #general", &self.input).on_input(Msg::Input).padding([10.0, 12.0]).size(tokens::FS_UI).width(280).style(style::input::default).id("base-input"),
            toggler(self.switch).on_toggle(Msg::Switch).size(20.0).style(style::toggle::default),
            checkbox(self.check).label("Strip photo details").on_toggle(Msg::Check).size(16).style(style::checkbox::default),
            radio("Everyone", 0u8, self.radio, Msg::Radio).size(16).style(style::radio::default),
            radio("Friends", 1u8, self.radio, Msg::Radio).size(16).style(style::radio::default),
            container(slider(0.0..=100.0, self.slide, Msg::Slide).style(style::slider::default)).width(160),
        ]
        .spacing(tokens::S4)
        .align_y(Alignment::Center);

        let avatars = row![
            Avatar::new("alice", "Alice Liddell").size(AvatarSize::Xs),
            Avatar::new("bob", "Bob").size(AvatarSize::Sm).presence(Some(Presence::Online)),
            Avatar::new("carol", "Carol Danvers").presence(Some(Presence::Idle)),
            Avatar::new("dave", "Dave").size(AvatarSize::Lg).presence(Some(Presence::Dnd)),
            Avatar::new("eve", "Eve Online").size(AvatarSize::Lg).picture(Some(&self.picture)).presence(Some(Presence::Offline)),
            Avatar::new("frank", "Frank Ocean").size(AvatarSize::Xl).presence(Some(Presence::Online)).speaking(true),
            Avatar::new("gina", "Gina").size(AvatarSize::Xl).picture(Some(&self.picture)),
        ]
        .spacing(tokens::S4)
        .align_y(Alignment::Center);

        let glyphs = row(Icon::ALL.iter().take(36).map(|i| icons.themed(*i, 20.0, |p| p.text).into())).spacing(tokens::S2);

        let target = container(text("Right-click me for the server menu").size(tokens::FS_UI).style(style::text::body))
            .padding(tokens::S4)
            .width(Length::Fill)
            .style(style::container::card);
        let context = menu::context(target, self.menu.as_ref(), icons, Msg::OpenMenu, Msg::Menu);

        let pinned = popover::popover(
            button(row![icons.themed(Icon::Pin, 16.0, |p| p.text), text("Pinned").size(tokens::FS_UI).font(fonts::MEDIUM)].spacing(6).align_y(Alignment::Center))
                .padding([8.0, 12.0])
                .on_press(Msg::Popover(!self.popover))
                .style(style::button::secondary),
            self.popover.then(|| {
                popover::card(column![
                    text("Pinned messages").size(tokens::FS_UI).font(fonts::BOLD).style(style::text::strong),
                    text("Meeting moved to Thursday").size(tokens::FS_SM).style(style::text::muted),
                ]
                .spacing(tokens::S1)
                .width(240))
            }),
            Placement::BELOW,
            Msg::Popover(false),
        );

        let page = column![
            text("Dissent UI kit").size(tokens::FS_TITLE).font(fonts::BOLD).style(style::text::strong),
            text("Buttons, inputs, switches and pills from components/ui").size(tokens::FS_SM).style(style::text::muted),
            buttons,
            tabs,
            controls,
            separator(),
            avatars,
            glyphs,
            row![context, pinned].spacing(tokens::S4).align_y(Alignment::Center),
        ]
        .spacing(tokens::S5)
        .padding(tokens::S6);

        let app = container(scroll(page).height(Length::Fill)).width(Length::Fill).height(Length::Fill).style(|theme| {
            let p = palette::Palette::of(theme);
            style::container::surface(p, p.chat)
        });
        let app = iced::widget::stack![app, self.toasts.view(icons, Msg::Toast)];

        let mut layers = Vec::new();
        if self.dialog {
            let content = modal::dialog("Create Channel")
                .description("Text channels hold messages; voice channels hold calls.")
                .close(icons, Msg::CloseDialog)
                .push(text_input("new-channel", &self.input).on_input(Msg::Input).padding([10.0, 12.0]).style(style::input::default).id("dialog-a"))
                .push(text_input("topic", &self.input).on_input(Msg::Input).padding([10.0, 12.0]).style(style::input::default).id("dialog-b"))
                .action(button(label("Cancel")).padding([10.0, 20.0]).on_press(Msg::CloseDialog).style(style::button::ghost))
                .action(button(label("Create Channel")).padding([10.0, 20.0]).on_press(Msg::CloseDialog).style(style::button::primary));
            layers.push(Layer::new(content, Some(Msg::CloseDialog)));
        }
        if let Some(confirm) = &self.confirm {
            layers.push(confirm.layer(Msg::Confirmed, Msg::CancelConfirm));
        }
        modal::host(app, layers)
    }
}

const SIZE: Size = Size { width: 1100.0, height: 720.0 };

fn sim(g: &Gallery) -> Simulator<'_, Msg> {
    let settings = iced::Settings { fonts: fonts::ALL.iter().map(|f| std::borrow::Cow::Borrowed(*f)).collect(), default_font: fonts::SANS, ..Default::default() };
    Simulator::with_size(settings, SIZE, g.view())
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

/// Renders the gallery, in both modes and with each overlay open, to PNGs in `$DISSENT_UI_SHOTS`.
#[tokio::test]
#[ignore = "writes screenshots: DISSENT_UI_SHOTS=<dir> cargo test -p dissent-desktop-iced screenshots -- --ignored"]
async fn screenshots() {
    let Ok(dir) = std::env::var("DISSENT_UI_SHOTS") else { return };
    let dir = std::path::PathBuf::from(dir);
    for mode in [Mode::Dark, Mode::Light] {
        let name = |s: &str| dir.join(format!("{s}-{mode:?}").to_lowercase());
        let mut g = Gallery::new(mode);
        let _ = g.toasts.push(ToastKind::Info, "Channel moved to Voice", vec![("Undo".into(), Act::Undo)]);
        let _ = g.toasts.push(ToastKind::Error, "Could not reach the relay", vec![]);
        let theme = g.kit.theme.clone();
        let shot = |g: &Gallery, file: std::path::PathBuf, cursor: Option<Point>| {
            // The simulator names the file `<stem>-<renderer>.png` and never overwrites one that differs.
            let stem = file.file_name().unwrap().to_string_lossy().to_string();
            for old in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                let n = old.file_name().to_string_lossy().to_string();
                if n.starts_with(&format!("{stem}-")) && n.ends_with(".png") {
                    let _ = std::fs::remove_file(old.path());
                }
            }
            let mut ui = sim(g);
            if let Some(c) = cursor {
                ui.point_at(c);
            }
            ui.snapshot(&theme).expect("snapshot").matches_image(&file).expect("png written");
        };
        shot(&g, name("kit"), None);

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
        shot(&g, name("menu"), None);
        g.menu = None;

        g.popover = true;
        shot(&g, name("popover"), None);
        g.popover = false;

        g.dialog = true;
        shot(&g, name("dialog"), None);
        g.dialog = false;
        g.update(Msg::AskLeave);
        shot(&g, name("confirm"), None);
    }
}
