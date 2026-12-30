//! The call area's views: the call screen (`call-body.tsx`, `screen-stage.tsx`, `dm-call-split.tsx`), the ringing
//! dialog (`incoming.tsx`), the share dialog (`share-dialog.tsx`), the lobby (`lobby.tsx`), the pop-out
//! (`stream-window.tsx`), the call bar and the sidebar's voice rows.

use dissent_core::{CallScope, CallView, ParticipantView, VoiceChannelView};
use iced::widget::{
    button, checkbox, column, container, image, mouse_area, pick_list, rich_text, row, scrollable, sensor, slider, span, stack, text, Space,
};
use iced::{border, Alignment, Background, Border, Color, Element, Length, Size, Theme};

use super::layout::{self, Arrangement, Main, Strip};
use super::ringing::QUICK_REPLIES;
use super::share::{self, Tab};
use super::{Board, Msg, Place, State, Toggle, TOR_CALL_NOTE, TOR_NO_VIDEO};
use crate::areas::Cx;
use crate::ui::avatar::{hue_of, oklch};
use crate::ui::modal::Layer;
use crate::ui::popover::{tip, TipPosition};
use crate::ui::{fonts, style, tokens, Avatar, AvatarSize, Icon, Kit, Palette};
use crate::video::{Fit, StreamKey, VideoHub};

pub const SYSTEM_DEFAULT: &str = "System default";
const METER_BARS: usize = 16;
const CONTROL: f32 = 56.0;

/// The pop-out window: 1280 by 720, at least 320 by 180. Closing goes through the app's close requests.
pub fn stream_window_settings() -> iced::window::Settings {
    iced::window::Settings {
        size: Size::new(1280.0, 720.0),
        min_size: Some(Size::new(320.0, 180.0)),
        exit_on_close_request: false,
        ..Default::default()
    }
}

/// Lit bars of the mic meter for a level in dBFS: -80 is none, -10 is all.
pub fn meter_bars(db: Option<f32>, on: bool) -> usize {
    match db {
        Some(db) if on => ((((db + 80.0) / 70.0).clamp(0.0, 1.0)) * METER_BARS as f32).round() as usize,
        _ => 0,
    }
}

fn tile_bg(root: &str) -> Color {
    oklch(0.26, 0.03, hue_of(root) as f32)
}

fn badge<'a>(content: impl Into<Element<'a, Msg>>) -> Element<'a, Msg> {
    container(content)
        .padding([4.0, 10.0])
        .style(|_| container::Style {
            background: Some(Background::Color(Color::from_rgba(0.0, 0.0, 0.0, 0.55))),
            text_color: Some(Color::WHITE),
            border: border::rounded(6.0),
            ..Default::default()
        })
        .into()
}

fn live_badge<'a>() -> Element<'a, Msg> {
    container(text("LIVE").size(11).font(fonts::BOLD).color(Color::WHITE))
        .padding([2.0, 6.0])
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(Palette::of(theme).danger)),
            border: border::rounded(4.0),
            ..Default::default()
        })
        .into()
}

/// A round control of the call: elevated, or tinted red while pressed.
fn round_style(pressed: bool, danger: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let p = Palette::of(theme);
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let (bg, fg) = if danger {
            (if hovered { p.danger_hover } else { p.danger }, Color::WHITE)
        } else if pressed {
            (p.danger_tint, p.danger_text)
        } else {
            (if hovered { p.elevated_hover } else { p.elevated }, p.text_strong)
        };
        let disabled = status == button::Status::Disabled;
        button::Style {
            background: Some(Background::Color(if disabled { Color { a: 0.5, ..bg } } else { bg })),
            text_color: fg,
            border: border::rounded(CONTROL),
            ..Default::default()
        }
    }
}

fn plain_style(_: &Theme, _: button::Status) -> button::Style {
    button::Style { background: None, text_color: Color::WHITE, ..Default::default() }
}

fn stage_button<'a>(kit: &'a Kit, icon: Icon, label: &'static str, on: Msg) -> Element<'a, Msg> {
    let b = button(kit.icons.view(icon, 16.0, Color::WHITE))
        .width(32)
        .height(32)
        .padding(8)
        .on_press(on)
        .style(|_, status| button::Style {
            background: Some(Background::Color(Color::from_rgba(0.0, 0.0, 0.0, if status == button::Status::Hovered { 0.75 } else { 0.55 }))),
            text_color: Color::WHITE,
            border: border::rounded(6.0),
            ..Default::default()
        });
    tip(b, label, TipPosition::Bottom)
}

fn control<'a>(kit: &'a Kit, icon: Icon, label: &'static str, pressed: bool, on: Option<Msg>, disabled_reason: Option<&'static str>) -> Element<'a, Msg> {
    let color = if pressed { kit.palette().danger_text } else { kit.palette().text_strong };
    let mut b = button(container(kit.icons.view(icon, 28.0, color)).center(Length::Fill)).width(CONTROL).height(CONTROL).padding(0).style(round_style(pressed, false));
    let disabled = on.is_none();
    if let Some(on) = on {
        b = b.on_press(on);
    }
    tip(b, if disabled { disabled_reason.unwrap_or(label) } else { label }, TipPosition::Top)
}

/// The call's header in the chat header's place (`CallHeader`, `.chat-header`): the speaker, the name, the count and
/// the end-to-end pill, 56 px tall over a 1 px border.
fn call_header<'a>(kit: &'a Kit, name: &'a str, meta: String, search: &'a str) -> Element<'a, Msg> {
    let p = kit.palette();
    let pill = container(
        row![kit.icons.view(Icon::Lock, 12.0, p.success_text), text("End-to-end encrypted").size(tokens::FS_META).font(fonts::SEMIBOLD).color(p.success_text)]
            .spacing(tokens::S1)
            .align_y(Alignment::Center),
    )
    .padding([0.0, tokens::S2])
    .height(22)
    .center_y(22)
    .style(|theme: &Theme| container::Style {
        background: Some(Background::Color(Palette::of(theme).success_tint)),
        border: border::rounded(tokens::PILL),
        ..Default::default()
    });
    let title = row![
        kit.icons.view(Icon::Volume2, tokens::ICON_LG, p.muted),
        text(name).size(tokens::FS_BODY).font(fonts::SEMIBOLD).style(style::text::strong).wrapping(text::Wrapping::None),
        text(meta).size(tokens::FS_META).style(style::text::muted),
        pill,
    ]
    .spacing(tokens::S2)
    .align_y(Alignment::Center);
    header_bar(title.into(), Some(header_search(kit, search)))
}

/// The header's search (`HeaderSearch`, `.search`): 232 by 40 on the rail colour, the glyph at the right. It searches
/// the conversation's messages, as the chat header's does.
fn header_search<'a>(kit: &'a Kit, value: &'a str) -> Element<'a, Msg> {
    let input = iced::widget::text_input("Search", value)
        .on_input(Msg::Search)
        .size(13)
        .padding(iced::Padding { top: 11.0, bottom: 11.0, left: 12.0, right: 36.0 })
        .style(|t: &Theme, s| {
            let p = Palette::of(t);
            let mut st = style::input::default(t, s);
            st.background = Background::Color(p.rail);
            st.border = Border { color: p.border, width: 1.0, radius: tokens::R2.into() };
            st
        });
    let glyph = container(kit.icons.view(Icon::Search, 16.0, kit.palette().muted)).align_right(Length::Fill).center_y(40).padding(iced::Padding { right: 12.0, ..Default::default() });
    stack![input, glyph].width(232).height(40).into()
}

/// A header in the chat header's place (`.chat-header`): `title` at the left, `tools` at the right, 56 px tall over
/// a 1 px border.
fn header_bar<'a>(title: Element<'a, Msg>, tools: Option<Element<'a, Msg>>) -> Element<'a, Msg> {
    let mut r = row![container(title).width(Length::Fill)].spacing(tokens::S2).align_y(Alignment::Center);
    if let Some(t) = tools {
        r = r.push(t);
    }
    let bar = container(r).padding(iced::Padding { top: 0.0, right: tokens::S2, bottom: 0.0, left: tokens::S4 }).height(tokens::HEADER_H - 1.0).center_y(tokens::HEADER_H - 1.0).width(Length::Fill);
    let line = container(Space::new()).width(Length::Fill).height(1).style(|theme: &Theme| container::Style { background: Some(Background::Color(Palette::of(theme).border)), ..Default::default() });
    column![bar, line].into()
}

/// `.pill.ok`: 22 px, success tint, 11 px semibold, with an optional leading mark.
fn ok_pill<'a>(mark: Option<Element<'a, Msg>>, label: String) -> Element<'a, Msg> {
    let mut r = row![].spacing(tokens::S1).align_y(Alignment::Center);
    if let Some(m) = mark {
        r = r.push(m);
    }
    r = r.push(text(label).size(tokens::FS_META).font(fonts::SEMIBOLD).style(|theme: &Theme| text::Style { color: Some(Palette::of(theme).success_text) }).wrapping(text::Wrapping::None));
    container(r)
        .padding([0.0, tokens::S2])
        .height(22)
        .center_y(22)
        .style(|theme: &Theme| container::Style { background: Some(Background::Color(Palette::of(theme).success_tint)), border: border::rounded(tokens::PILL), ..Default::default() })
        .into()
}

/// The time of day `ms` fell on, as the web UI's `clockLabel` ("10:08 AM"); empty for no time.
fn clock_label(ms: u64) -> String {
    use chrono::TimeZone;
    if ms == 0 {
        return String::new();
    }
    chrono::Local.timestamp_millis_opt(ms as i64).single().map_or_else(String::new, |t| t.format("%-I:%M %p").to_string())
}

/// `bg-success text-white hover:bg-success/90`, 8 px corners.
fn success_button(theme: &Theme, status: button::Status) -> button::Style {
    let p = Palette::of(theme);
    let bg = match status {
        button::Status::Hovered | button::Status::Pressed => Color { a: 0.9, ..p.success },
        button::Status::Disabled => Color { a: 0.5, ..p.success },
        button::Status::Active => p.success,
    };
    button::Style { background: Some(Background::Color(bg)), text_color: Color::WHITE, border: border::rounded(tokens::R2), ..Default::default() }
}

/// The lobby's device selects: 36 px, rail fill, 1 px border, 8 px corners.
fn select_style(theme: &Theme, status: pick_list::Status) -> pick_list::Style {
    let p = Palette::of(theme);
    pick_list::Style {
        text_color: p.text,
        placeholder_color: p.muted,
        handle_color: p.text,
        background: Background::Color(p.rail),
        border: Border { color: if matches!(status, pick_list::Status::Hovered | pick_list::Status::Opened { .. }) { p.text_strong } else { p.border }, width: 1.0, radius: tokens::R2.into() },
    }
}

fn section_title<'a>(t: &'a str) -> Element<'a, Msg> {
    text(t).size(tokens::FS_META).font(fonts::SEMIBOLD).style(style::text::muted).into()
}

impl State {
    /// The name of the open call: the voice channel, the person, or the group.
    pub fn call_name(&self) -> String {
        let Some(call) = self.call() else {
            return self.joining.as_ref().map_or_else(String::new, |(_, n)| n.clone());
        };
        match call.scope {
            CallScope::Channel => call.channel_name.as_ref().map_or_else(|| "Voice channel".into(), |n| format!("#{n}")),
            CallScope::Dm => call.participants.first().map(|p| p.display_name.clone()).or_else(|| self.live_name()).unwrap_or_else(|| "Direct call".into()),
            CallScope::Group => self.group_name.clone().or_else(|| self.live_name()).unwrap_or_else(|| "Group call".into()),
        }
    }

    fn live_name(&self) -> Option<String> {
        self.live.as_ref().and_then(|(_, q)| q.value()).map(|l| l.name.clone()).filter(|n| !n.is_empty())
    }

    // ----- The main column -----

    /// The main column for the open place: the call screen, the lobby, a joining or idle voice channel, or `chat`
    /// unchanged. `voice_channel` is the route's channel's name when it is a voice channel. For a direct or group
    /// call, `chat` goes below the stage.
    pub fn pane<'a, M: Clone + 'a>(
        &'a self,
        cx: &Cx<'a>,
        kit: &'a Kit,
        video: Option<&'a VideoHub>,
        voice_channel: Option<&'a str>,
        chat: Element<'a, M>,
        map: fn(Msg) -> M,
    ) -> Element<'a, M> {
        let Some(board) = self.board(cx.route, voice_channel.is_some()) else { return chat };
        match board {
            Board::Joining => {
                let name = self.joining.as_ref().map_or("", |(_, n)| n.as_str());
                let line = if name.starts_with('#') { format!("Joining {name}") } else { "Joining the voice channel".into() };
                let body: Element<'a, Msg> = container(
                    column![kit.icons.view(Icon::Volume2, 40.0, kit.palette().faint), text(line).size(tokens::FS_BODY).style(style::text::muted)]
                        .spacing(tokens::S2)
                        .align_x(Alignment::Center),
                )
                .center(Length::Fill)
                .into();
                let title = voice_channel.unwrap_or_else(|| name.trim_start_matches('#'));
                Element::from(column![call_header(kit, title, "Joining".into(), &self.search), body]).map(map)
            }
            Board::Idle => {
                let name = voice_channel.unwrap_or("");
                let (community, channel) = match cx.route {
                    crate::store::Route::Server { community, channel: Some(channel) } => (community.clone(), channel.clone()),
                    _ => (String::new(), String::new()),
                };
                let join = button(text("Join Voice").font(fonts::SEMIBOLD))
                    .padding([10.0, tokens::S5])
                    .style(style::button::primary);
                let body: Element<'a, Msg> = column![
                    kit.icons.view(Icon::Volume2, 40.0, kit.palette().faint),
                    text(format!("#{name}")).size(tokens::FS_HEAD).font(fonts::BOLD).style(style::text::strong),
                    text("No one is talking yet. Join to start the call.").style(style::text::muted),
                ]
                .spacing(tokens::S2)
                .align_x(Alignment::Center)
                .into();
                let idle: Element<'a, Msg> = container(column![body, join.on_press(Msg::JoinChannel { community, channel, name: name.to_owned() })].spacing(tokens::S4).align_x(Alignment::Center))
                    .center(Length::Fill)
                    .into();
                Element::from(column![call_header(kit, name, "No one here".into(), &self.search), idle]).map(map)
            }
            Board::Lobby => self.lobby(cx, kit).map(map),
            Board::Call => {
                let Some(call) = self.call() else { return chat };
                if self.fullscreen {
                    let full: Element<'a, Msg> = container(self.stage_view(cx, kit, video, false)).padding(tokens::S2).width(Length::Fill).height(Length::Fill).into();
                    return full.map(map);
                }
                if call.scope == CallScope::Channel {
                    // The channel's header (`CallHeader`), then the stage filling the pane: a voice channel's text is not
                    // shown beside it.
                    let name = call.channel_name.as_deref().or(voice_channel).unwrap_or("");
                    let stage = container(self.stage_view(cx, kit, video, false)).padding(tokens::S2).width(Length::Fill).height(Length::Fill);
                    return Element::from(column![call_header(kit, name, format!("{} in call", call.participants.len() + 1), &self.search), stage]).map(map);
                }
                self.split_view(cx, kit, video, chat, map)
            }
        }
    }

    fn split_view<'a, M: Clone + 'a>(&'a self, cx: &Cx<'a>, kit: &'a Kit, video: Option<&'a VideoHub>, chat: Element<'a, M>, map: fn(Msg) -> M) -> Element<'a, M> {
        let compact = self.collapsed;
        let stage = self.stage_view(cx, kit, video, compact).map(map);
        if compact {
            return column![self.split_header(kit, map), container(stage).padding([tokens::S2, tokens::S2]), container(chat).height(Length::Fill)].into();
        }
        let height = self.split_height;
        let stage_px = if height > 0.0 {
            (layout::clamp_split(self.split, height) * (height - layout::DIVIDER_PX).max(0.0)).round()
        } else {
            300.0
        };
        let divider = mouse_area(
            container(container(Space::new()).width(40).height(4).style(|theme: &Theme| container::Style {
                background: Some(Background::Color(Palette::of(theme).border)),
                border: border::rounded(2.0),
                ..Default::default()
            }))
            .center_x(Length::Fill)
            .center_y(layout::DIVIDER_PX),
        )
        .interaction(iced::mouse::Interaction::ResizingVertically)
        .on_press(map(Msg::DragStart))
        .on_double_click(map(Msg::SplitReset));
        let body = column![
            container(stage).height(stage_px).padding(iced::Padding { top: tokens::S2, right: tokens::S2, bottom: 0.0, left: tokens::S2 }),
            divider,
            container(chat).height(Length::Fill),
        ];
        let tracked = mouse_area(body).on_move(move |p| map(Msg::DragMove(p))).on_release(map(Msg::DragEnd));
        let split: Element<'a, M> = sensor(tracked).on_show(move |s| map(Msg::SplitSize(s))).on_resize(move |s| map(Msg::SplitSize(s))).into();
        column![self.split_header(kit, map), split].into()
    }

    /// A direct or group call's header over the split (`CallHeader`): the person or group, the count, the pill. The
    /// chat below goes without its own header (the app passes the chat's body for a call board).
    fn split_header<'a, M: Clone + 'a>(&'a self, kit: &'a Kit, map: fn(Msg) -> M) -> Element<'a, M> {
        let count = self.call().map_or(0, |c| c.participants.len() + 1);
        let name = self.call_name();
        let title = row![
            kit.icons.view(Icon::Volume2, tokens::ICON_LG, kit.palette().muted),
            text(name).size(tokens::FS_BODY).font(fonts::SEMIBOLD).style(style::text::strong).wrapping(text::Wrapping::None),
            text(format!("{count} in call")).size(tokens::FS_META).style(style::text::muted),
            ok_pill(Some(kit.icons.view(Icon::Lock, 12.0, kit.palette().success_text).into()), "End-to-end encrypted".into()),
        ]
        .spacing(tokens::S2)
        .align_y(Alignment::Center);
        header_bar(title.into(), Some(header_search(kit, &self.search))).map(map)
    }

    /// The stage: the route banner, the tiles and the controls; one strip of avatars and the controls when compact.
    fn stage_view<'a>(&'a self, cx: &Cx<'a>, kit: &'a Kit, video: Option<&'a VideoHub>, compact: bool) -> Element<'a, Msg> {
        let Some(call) = self.call() else { return Space::new().into() };
        let controls = self.controls(kit, call);
        let surface = |theme: &Theme| container::Style { background: Some(Background::Color(Palette::of(theme).ink)), border: border::rounded(tokens::R2), ..Default::default() };
        if compact {
            let mut people = row![].spacing(tokens::S2).align_y(Alignment::Center);
            if let Some((root, name)) = self.me() {
                people = people.push(Avatar::new(root, name).size(AvatarSize::Sm).speaking(call.self_speaking));
            }
            for p in &call.participants {
                people = people.push(Avatar::new(&p.root_id, &p.display_name).size(AvatarSize::Sm).speaking(p.speaking));
            }
            return container(row![container(people).width(Length::Fill), controls].spacing(tokens::S3).align_y(Alignment::Center))
                .padding([tokens::S2, tokens::S3])
                .style(surface)
                .into();
        }
        let plan = self.plan(cx.route);
        let sharing = matches!(plan.arrangement, Arrangement::Stage { main: Main::Screen(_), .. });
        let banner: Element<'a, Msg> = if sharing && !call.cannot_decrypt { Space::new().into() } else { self.route_banner(kit, call) };
        let tiles: Element<'a, Msg> = match &plan.arrangement {
            Arrangement::Hidden => Space::new().width(Length::Fill).height(Length::Fill).into(),
            Arrangement::Grid { cols, tile } => self.grid(kit, video, call, *cols, *tile),
            Arrangement::Stage { main, strip, strip_tile, .. } => self.screen_stage(kit, video, call, main.clone(), strip.clone(), *strip_tile),
        };
        let tiles = sensor(container(tiles).width(Length::Fill).height(Length::Fill)).on_show(Msg::StageSize).on_resize(Msg::StageSize);
        let mut body = column![banner, tiles].spacing(0);
        if self.tor() {
            body = body.push(
                container(row![kit.icons.view(Icon::TriangleAlert, 16.0, kit.palette().warn), text(TOR_CALL_NOTE).size(tokens::FS_META).color(kit.palette().warn)].spacing(tokens::S2))
                    .center_x(Length::Fill),
            );
        }
        body = body.push(container(controls).center_x(Length::Fill).height(80).center_y(80));
        let mut layers: Vec<Element<'a, Msg>> = vec![body.into()];
        if self.stats_open {
            layers.push(container(self.stats(kit, video, call)).align_right(Length::Fill).align_top(Length::Fill).padding(tokens::S3).into());
        }
        container(stack(layers)).width(Length::Fill).height(Length::Fill).style(surface).into()
    }

    fn controls<'a>(&'a self, kit: &'a Kit, call: &'a CallView) -> Element<'a, Msg> {
        let tor = self.tor();
        let muted = self.muted();
        let deafened = self.deafened();
        let camera = self.camera();
        let mut r = row![
            control(kit, if muted { Icon::MicOff } else { Icon::Mic }, if muted { "Unmute microphone" } else { "Mute microphone" }, muted, Some(Msg::Toggle(Toggle::Mute)), None),
            control(kit, Icon::Headphones, if deafened { "Undeafen" } else { "Deafen" }, deafened, Some(Msg::Toggle(Toggle::Deafen)), None),
            control(
                kit,
                if camera { Icon::Video } else { Icon::VideoOff },
                if camera { "Turn camera off" } else { "Turn camera on" },
                camera,
                (!tor || camera).then_some(Msg::Toggle(Toggle::Camera)),
                Some(TOR_NO_VIDEO),
            ),
        ]
        .spacing(tokens::S3)
        .align_y(Alignment::Center);
        if self.screen() {
            r = r.push(control(kit, Icon::Settings2, "Stream settings", false, Some(Msg::OpenStreamSettings), None));
            let stop = button(container(kit.icons.view(Icon::MonitorOff, 28.0, Color::WHITE)).center(Length::Fill))
                .width(CONTROL)
                .height(CONTROL)
                .padding(0)
                .style(round_style(false, true))
                .on_press(Msg::Toggle(Toggle::Screen));
            r = r.push(tip(stop, "Stop streaming", TipPosition::Top));
        } else {
            r = r.push(control(kit, Icon::Monitor, "Share screen", false, (!tor).then_some(Msg::OpenShare), Some(TOR_NO_VIDEO)));
        }
        if call.scope != CallScope::Channel {
            let collapsed = self.collapsed;
            r = r.push(control(kit, if collapsed { Icon::ChevronDown } else { Icon::ChevronUp }, if collapsed { "Expand the call" } else { "Collapse the call" }, false, Some(Msg::ToggleCollapsed), None));
        }
        // A channel call's details are in the right column (`right_panel`); a direct or group call keeps its stats here.
        if call.scope != CallScope::Channel {
            r = r.push(control(kit, Icon::Info, if self.stats_open { "Hide call stats" } else { "Call stats" }, self.stats_open, Some(Msg::ToggleStats), None));
        }
        if let Some(key) = self.env.as_ref().and_then(|e| e.ptt_key.as_deref()) {
            let pill = if self.ptt_held { crate::ui::Pill::Success } else { crate::ui::Pill::Neutral };
            r = r.push(tip(crate::ui::pill(format!("PTT {key}"), pill), "Push to talk", TipPosition::Top));
        }
        let leave = button(container(kit.icons.view(Icon::PhoneOff, 28.0, Color::WHITE)).center(Length::Fill))
            .width(72)
            .height(CONTROL)
            .padding(0)
            .style(round_style(false, true))
            .on_press(Msg::Leave);
        r.push(tip(leave, "Leave call", TipPosition::Top)).into()
    }

    fn route_banner<'a>(&'a self, kit: &'a Kit, call: &'a CallView) -> Element<'a, Msg> {
        let p = kit.palette();
        let style = |theme: &Theme| container::Style { background: Some(Background::Color(Palette::of(theme).sidebar)), border: border::rounded(tokens::R2), ..Default::default() };
        if call.cannot_decrypt {
            let line = "You can\u{2019}t hear this call: its audio is arriving, and this device can\u{2019}t decrypt it. Try leaving and joining again.";
            return container(row![kit.icons.view(Icon::TriangleAlert, 20.0, p.danger_text), text(line).color(p.danger_text)].spacing(tokens::S3))
                .padding([10.0, tokens::S4])
                .width(Length::Fill)
                .style(style)
                .into();
        }
        let (forwarder, backup, volunteer) = route_parties(call);
        // One sentence that flows as a paragraph: the strong lead, then the muted rest.
        let (lead, rest) = match forwarder {
            Some(f) => (
                format!("Forwarded by {f}."),
                if volunteer {
                    " They aren\u{2019}t in the call. Their computer passes everyone\u{2019}s sealed streams along and can\u{2019}t open them.".to_string()
                } else {
                    format!(" Their computer passes everyone\u{2019}s sealed streams along and can\u{2019}t open them. {} is ready as backup.", backup.unwrap_or("Someone else"))
                },
            ),
            None => (call.route.title.clone(), if call.route.detail.is_empty() { String::new() } else { format!(" {}", call.route.detail) }),
        };
        let words: Element<'a, Msg> = rich_text::<(), Msg, Theme, iced::Renderer>([span(lead).font(fonts::SEMIBOLD).color(p.text_strong), span(rest).color(p.muted)])
            .size(tokens::FS_UI)
            .width(Length::Fill)
            .into();
        let reading = quality_line(call);
        let banner = row![kit.icons.view(Icon::ShieldCheck, 20.0, p.accent_text), words, text(reading).font(fonts::MONO).size(tokens::FS_META).style(style::text::muted)]
            .spacing(tokens::S3)
            .align_y(Alignment::Center);
        container(container(banner).padding([10.0, tokens::S4]).width(Length::Fill).style(style)).padding(iced::Padding { top: tokens::S3, right: tokens::S3, bottom: 0.0, left: tokens::S3 }).into()
    }

    /// One person's tile: the camera while it has pictures, else the avatar, with the name, mute flag and badges.
    fn person_tile<'a>(&'a self, kit: &'a Kit, video: Option<&'a VideoHub>, call: &'a CallView, root: &'a str, size: Size, fit: Fit) -> Element<'a, Msg> {
        let me = self.me().filter(|(r, _)| *r == root);
        let person = call.participants.iter().find(|p| p.root_id == root);
        let (name, speaking, muted): (&str, bool, bool) = match (me, person) {
            (Some((_, n)), _) => (n, call.self_speaking, self.muted()),
            (None, Some(p)) => (p.display_name.as_str(), p.speaking, p.muted),
            (None, None) => ("", false, false),
        };
        let key = StreamKey::camera(root);
        let picture: Option<Element<'a, Msg>> = if me.is_some() {
            self.self_camera.as_ref().filter(|_| self.camera()).map(|h| image(h.clone()).width(Length::Fill).height(Length::Fill).content_fit(iced::ContentFit::Cover).into())
        } else {
            video.filter(|v| self.has_picture(v, &key)).and_then(|v| v.tile(&key)).map(|t| t.fit(fit).view())
        };
        let has_picture = picture.is_some();
        let face: Element<'a, Msg> = match picture {
            Some(p) => p,
            // `h-[min(6rem,55%)]`, initials at `clamp(11px, 2.2vh, 31px)` of the 900 px window.
            None => {
                let px = (size.height * 0.55).min(96.0).floor();
                container(Avatar::new(root, name).size(AvatarSize::Xl).custom_px(px, (px * 0.21).clamp(11.0, 20.0)).speaking(speaking)).center(Length::Fill).into()
            }
        };
        let mut label = row![].spacing(6).align_y(Alignment::Center);
        if muted {
            label = label.push(kit.icons.view(Icon::MicOff, 14.0, kit.palette().danger_text));
        }
        label = label.push(text(if me.is_some() { format!("{name} (you)") } else { name.to_owned() }).size(tokens::FS_CAPTION).font(fonts::MEDIUM));
        let mut layers: Vec<Element<'a, Msg>> = vec![face, container(badge(label)).align_bottom(Length::Fill).align_left(Length::Fill).padding(10).into()];
        let mut top_right = row![].spacing(6);
        if let Some(p) = person {
            if p.forwarder {
                top_right = top_right.push(badge(text("Forwarding").size(tokens::FS_META)));
            }
            if p.screen {
                top_right = top_right.push(live_badge());
            }
            if p.video_paused && has_picture {
                layers.push(
                    container(badge(row![kit.icons.view(Icon::Pause, 14.0, Color::WHITE), text("Paused to save bandwidth").size(tokens::FS_META)].spacing(6)))
                        .align_top(Length::Fill)
                        .align_left(Length::Fill)
                        .padding(10)
                        .into(),
                );
            }
        } else if me.is_some() && self.screen() {
            top_right = top_right.push(live_badge());
        }
        layers.push(container(top_right).align_top(Length::Fill).align_right(Length::Fill).padding(10).into());
        let bg = tile_bg(root);
        let tile = container(stack(layers)).width(size.width).height(size.height).clip(true).style(move |theme: &Theme| container::Style {
            background: Some(Background::Color(bg)),
            border: Border { color: if speaking { Palette::of(theme).success } else { Color::TRANSPARENT }, width: if speaking { 3.0 } else { 0.0 }, radius: tokens::R2.into() },
            ..Default::default()
        });
        let spotlit = matches!(&self.mode, layout::Mode::Spotlight(r) if r == root);
        let on = Msg::Spotlight((!spotlit).then(|| root.to_owned()));
        button(tile).padding(0).style(plain_style).on_press(on).into()
    }

    fn grid<'a>(&'a self, kit: &'a Kit, video: Option<&'a VideoHub>, call: &'a CallView, cols: usize, tile: Size) -> Element<'a, Msg> {
        let mut roots: Vec<&'a str> = Vec::new();
        if let Some((me, _)) = self.me() {
            roots.push(me);
        }
        roots.extend(call.participants.iter().map(|p| p.root_id.as_str()));
        let rows = roots.chunks(cols.max(1)).map(|chunk| row(chunk.iter().map(|r| self.person_tile(kit, video, call, r, tile, Fit::Cover))).spacing(layout::TILE_GAP).into());
        container(column(rows).spacing(layout::TILE_GAP).align_x(Alignment::Center)).center(Length::Fill).padding(layout::GRID_PAD).into()
    }

    fn screen_picture<'a>(&'a self, video: Option<&'a VideoHub>, root: &str) -> Element<'a, Msg> {
        let mine = self.me().is_some_and(|(m, _)| m == root);
        if mine {
            return match &self.self_screen {
                Some(h) => image(h.clone()).width(Length::Fill).height(Length::Fill).into(),
                None => Space::new().width(Length::Fill).height(Length::Fill).into(),
            };
        }
        video.and_then(|v| v.tile(&StreamKey::screen(root))).map_or_else(|| Space::new().width(Length::Fill).height(Length::Fill).into(), |t| t.fit(Fit::Contain).view())
    }

    fn name_of<'a>(&'a self, call: &'a CallView, root: &str) -> &'a str {
        if let Some((m, n)) = self.me() {
            if m == root {
                return n;
            }
        }
        call.participants.iter().find(|p| p.root_id == root).map_or("", |p| p.display_name.as_str())
    }

    /// A root id borrowed from the call state, so tiles can borrow it for the view's lifetime.
    fn root_ref<'a>(&'a self, call: &'a CallView, root: &str) -> Option<&'a str> {
        match self.me() {
            Some((m, _)) if m == root => Some(m),
            _ => call.participants.iter().find(|p| p.root_id == root).map(|p| p.root_id.as_str()),
        }
    }

    fn screen_stage<'a>(&'a self, kit: &'a Kit, video: Option<&'a VideoHub>, call: &'a CallView, main: Main, strip: Vec<Strip>, strip_tile: Size) -> Element<'a, Msg> {
        let black = |_: &Theme| container::Style { background: Some(Background::Color(Color::BLACK)), border: border::rounded(tokens::R2), ..Default::default() };
        let main_view: Element<'a, Msg> = match &main {
            Main::Camera(root) => match self.root_ref(call, root) {
                Some(root) => container(self.person_tile_fill(kit, video, call, root)).width(Length::Fill).height(Length::Fill).into(),
                None => Space::new().width(Length::Fill).height(Length::Fill).into(),
            },
            Main::Screen(root) => {
                let mine = self.me().is_some_and(|(m, _)| m == root);
                let name = self.name_of(call, root);
                let popped = self.popout.as_ref().is_some_and(|p| p.root_id == *root && p.window.is_some());
                let picture: Element<'a, Msg> = if popped {
                    container(
                        column![
                            text(format!("{name}\u{2019}s screen is in its own window.")),
                            button(text("Bring it back")).style(style::button::secondary).padding([6.0, tokens::S3]).on_press(Msg::BringBack),
                        ]
                        .spacing(tokens::S2)
                        .align_x(Alignment::Center),
                    )
                    .center(Length::Fill)
                    .into()
                } else {
                    self.screen_picture(video, root)
                };
                let who = badge(row![kit.icons.view(Icon::Monitor, 14.0, Color::WHITE), text(if mine { format!("{name} (you)") } else { name.to_owned() }).size(tokens::FS_CAPTION)].spacing(6));
                let mut top_left = row![].spacing(6);
                if let Some(h) = video.and_then(|v| v.stats(&StreamKey::screen(root))).map(|s| s.height).filter(|h| *h > 0) {
                    top_left = top_left.push(badge(text(format!("{h}p")).size(11).font(fonts::SEMIBOLD)));
                }
                top_left = top_left.push(live_badge());
                let mut tools = row![].spacing(6).align_y(Alignment::Center);
                let sound = call.participants.iter().any(|p| p.root_id == *root && p.screen_audio);
                if sound {
                    let volume = self.volume_of(root);
                    let r = root.clone();
                    let mute = button(kit.icons.view(if volume > 0 { Icon::Volume2 } else { Icon::VolumeX }, 16.0, Color::WHITE))
                        .padding(8)
                        .style(plain_style)
                        .on_press(Msg::ToggleStreamMute(root.clone()));
                    tools = tools.push(badge(row![tip(mute, if volume > 0 { "Mute the stream" } else { "Unmute the stream" }, TipPosition::Bottom), slider(0..=200u32, volume, move |v| Msg::ScreenVolume(r.clone(), v)).step(5u32).width(80)].align_y(Alignment::Center)));
                }
                if !mine && !popped {
                    tools = tools.push(stage_button(kit, Icon::ExternalLink, "Open in its own window", Msg::PopOut(root.clone())));
                }
                tools = tools.push(stage_button(kit, if self.strip_open { Icon::ChevronDown } else { Icon::ChevronUp }, if self.strip_open { "Hide people" } else { "Show people" }, Msg::ToggleStrip));
                tools = tools.push(stage_button(kit, if self.on_top { Icon::PinOff } else { Icon::Pin }, if self.on_top { "Stop staying on top" } else { "Stay on top" }, Msg::ToggleOnTop));
                tools = tools.push(stage_button(kit, if self.fullscreen { Icon::Minimize } else { Icon::Maximize }, if self.fullscreen { "Exit full screen" } else { "Full screen" }, Msg::ToggleFullscreen));
                let layers = stack![
                    container(picture).width(Length::Fill).height(Length::Fill).style(black),
                    container(who).align_bottom(Length::Fill).align_left(Length::Fill).padding(10),
                    container(top_left).align_top(Length::Fill).align_left(Length::Fill).padding(10),
                    container(tools).align_top(Length::Fill).align_right(Length::Fill).padding(10),
                ];
                mouse_area(layers).on_double_click(Msg::ToggleFullscreen).into()
            }
        };
        let mut col = column![main_view].spacing(layout::STAGE_PAD).padding(layout::STAGE_PAD);
        if !strip.is_empty() {
            let items: Vec<Element<'a, Msg>> = strip.into_iter().map(|item| match item {
                Strip::Screen(root) => {
                    let name = self.name_of(call, &root);
                    let mine = self.me().is_some_and(|(m, _)| m == root);
                    let inner = stack![
                        container(self.screen_picture(video, &root)).width(Length::Fill).height(Length::Fill).style(black),
                        container(live_badge()).align_top(Length::Fill).align_right(Length::Fill).padding(6),
                        container(badge(text(if mine { "You".to_owned() } else { name.to_owned() }).size(tokens::FS_CAPTION))).align_bottom(Length::Fill).align_left(Length::Fill).padding(6),
                    ];
                    button(container(inner).width(strip_tile.width).height(strip_tile.height)).padding(0).style(plain_style).on_press(Msg::PickSharer(root)).into()
                }
                Strip::Person(root) => match self.root_ref(call, &root) {
                Some(root) => self.person_tile(kit, video, call, root, strip_tile, Fit::Cover),
                None => Space::new().into(),
            },
            }).collect();
            col = col.push(container(scrollable(row(items).spacing(tokens::S2)).direction(scrollable::Direction::Horizontal(scrollable::Scrollbar::new().width(4).scroller_width(4)))).center_x(Length::Fill).height(strip_tile.height));
        }
        let block: Element<'a, Msg> = col.into();
        block
    }

    fn person_tile_fill<'a>(&'a self, kit: &'a Kit, video: Option<&'a VideoHub>, call: &'a CallView, root: &'a str) -> Element<'a, Msg> {
        // Fill the main area: a tile has a fixed size, so the stage's own size is used.
        let size = self.stage.map_or(Size::new(640.0, 360.0), |s| {
            let strip = if self.strip_open && s.height >= layout::STRIP_MIN_STAGE { ((s.height - 2.0 * layout::STAGE_PAD) * layout::STRIP_SHARE).clamp(layout::STRIP_MIN, layout::STRIP_MAX) + layout::STAGE_PAD } else { 0.0 };
            Size::new((s.width - 2.0 * layout::STAGE_PAD).max(1.0), (s.height - 2.0 * layout::STAGE_PAD - strip).max(1.0))
        });
        self.person_tile(kit, video, call, root, size, Fit::Contain)
    }

    /// The call's details and its numbers: route, forwarder, quality, encryption, and each shown stream's decoder.
    pub fn stats<'a>(&'a self, kit: &'a Kit, video: Option<&'a VideoHub>, call: &'a CallView) -> Element<'a, Msg> {
        let _ = kit;
        let (forwarder, backup, volunteer) = route_parties(call);
        let mut parts: Vec<Element<'a, Msg>> = vec![text("Call details").font(fonts::SEMIBOLD).style(style::text::strong).into()];
        let mut section = |title: &'static str, body: String| {
            parts.push(column![section_title(title), text(body).size(tokens::FS_SM)].spacing(tokens::S1).into());
        };
        section("Route", format!("{} {}", call.route.title, call.route.detail).trim().to_string());
        if let Some(f) = forwarder {
            section(
                "Forwarded by",
                if volunteer { format!("{f} \u{b7} not in the call, helping forward this server\u{2019}s calls") } else { format!("{f} \u{b7} chosen automatically for a strong, wired connection") },
            );
        }
        if let Some(b) = backup {
            section("Backup", format!("{b} \u{b7} connected and ready to take over"));
        }
        let q = &call.quality;
        section(
            "Quality",
            format!(
                "{} \u{b7} {:.1}% loss \u{b7} {} ms jitter{}",
                q.rtt_ms.map_or_else(|| "No round trip yet".into(), |r| format!("{} ms round trip", r.round())),
                q.loss_pct,
                q.jitter_ms.round(),
                if q.flagged > 0 { format!(" \u{b7} {} frames flagged", q.flagged) } else { String::new() }
            ),
        );
        section("Connection", format!("{:?} \u{b7} key epoch {} \u{b7} {} frames received", call.topology, call.key_epoch, call.frames_received));
        section("Encryption", "Streams are sealed on each device. A forwarder passes them on and can\u{2019}t open them.".into());
        if forwarder.is_some() {
            section("What the forwarder sees", "Who is speaking and how loudly, so it can pick the active speakers. Never what is said.".into());
        }
        if let Some(v) = video {
            for (key, width) in &self.shown {
                if let Some(s) = v.stats(key) {
                    let name = self.name_of(call, &key.root_id);
                    let kind = if key.screen { "screen" } else { "camera" };
                    section(
                        "Video",
                        format!(
                            "{name} {kind}: {}x{} in a {width} px tile \u{b7} {} decoded, {} dropped, {} errors, {} keyframe asks \u{b7} {:.1} ms per frame",
                            s.width,
                            s.height,
                            s.decoded,
                            s.dropped,
                            s.decode_errors,
                            s.keyframe_requests,
                            s.avg_decode.as_secs_f64() * 1000.0
                        ),
                    );
                }
            }
        }
        let col = column(parts).spacing(tokens::S2);
        container(scrollable(col).height(Length::Shrink)).width(340).max_height(420).padding(tokens::S3).style(style::container::menu).into()
    }

    // ----- Overlays -----

    /// The dialogs over the app: the share dialog, and the ringing call on top. Pass them to `ui::modal::host`.
    pub fn layers<'a>(&'a self, kit: &'a Kit) -> Vec<Layer<'a, Msg>> {
        let mut out = Vec::new();
        if let Some(d) = &self.share {
            out.push(Layer::new(self.share_dialog(kit, d), Some(Msg::CloseShare)));
        }
        if let Some(r) = &self.ringing {
            out.push(Layer::new(self.ringing_dialog(kit, r), Some(Msg::Decline)));
        }
        out
    }

    fn ringing_dialog<'a>(&'a self, kit: &'a Kit, r: &'a super::ringing::Ringing) -> Element<'a, Msg> {
        // `incoming.tsx`: 540 px on the chat colour, 12 px corners, everything centred.
        let p = kit.palette();
        let group = r.is_group();
        // Two overlapping faces for a group (`-ml-[18px]`), the caller's for a direct call.
        let faces: Element<'a, Msg> = if group {
            let list: Vec<&super::ringing::Member> = r.members_in.iter().take(2).collect();
            let mut layers: Vec<Element<'a, Msg>> = vec![Space::new().width(80.0 * list.len() as f32 - if list.len() > 1 { 18.0 } else { 0.0 }).height(80).into()];
            for (i, m) in list.iter().enumerate() {
                layers.push(iced::widget::pin(Avatar::new(&m.root_id, &m.display_name).size(AvatarSize::Xl)).x(i as f32 * 62.0).into());
            }
            stack(layers).into()
        } else {
            Avatar::new(&r.caller.root_id, &r.caller.display_name).size(AvatarSize::Xl).into()
        };
        // The pulsing rings held still, as with reduced motion: faint 2 px success circles.
        let ring = |d: f32, a: f32| -> Element<'a, Msg> {
            container(Space::new()).width(d).height(d).style(move |theme: &Theme| container::Style {
                border: Border { color: Color { a, ..Palette::of(theme).success }, width: 2.0, radius: (d / 2.0).into() },
                ..Default::default()
            }).into()
        };
        let stage = stack![
            container(ring(200.0, 0.2)).center(200),
            container(ring(170.0, 0.35)).center(200),
            container(faces).center(200),
        ]
        .width(200)
        .height(200);
        let pill = |icon: Option<Icon>, label: String, ok: bool| -> Element<'a, Msg> {
            let color = if ok { p.success_text } else { p.muted };
            let mut r = row![].spacing(6).align_y(Alignment::Center);
            if let Some(i) = icon {
                r = r.push(kit.icons.view(i, 14.0, color));
            }
            r = r.push(text(label).size(tokens::FS_META).font(fonts::SEMIBOLD).color(color));
            container(r)
                .height(26)
                .center_y(26)
                .padding([0.0, 10.0])
                .style(move |theme: &Theme| {
                    let pal = Palette::of(theme);
                    container::Style { background: Some(Background::Color(if ok { pal.success_tint } else { pal.elevated })), border: border::rounded(tokens::PILL), ..Default::default() }
                })
                .into()
        };
        let mut pills = row![pill(Some(Icon::Lock), "End-to-end encrypted".into(), true)].spacing(tokens::S2);
        if r.verified {
            pills = pills.push(pill(Some(Icon::ShieldCheck), "Safety number verified".into(), true));
        }
        pills = pills.push(pill(None, if group { format!("{} of {} in call", r.in_call, r.total) } else { "Direct call".into() }, false));
        let answer_button = |label: &'static str, accept: bool, on: Msg| -> Element<'a, Msg> {
            let icon = if accept { Icon::Phone } else { Icon::PhoneOff };
            let mut b = button(container(kit.icons.view(icon, 28.0, Color::WHITE)).center(Length::Fill)).width(72).height(72).padding(0).style(move |theme: &Theme, status| {
                let p = Palette::of(theme);
                let bg = if accept { p.success } else { Color::from_rgb8(0xd9, 0x30, 0x2c) };
                button::Style {
                    background: Some(Background::Color(if status == button::Status::Disabled { Color { a: 0.5, ..bg } } else { bg })),
                    text_color: Color::WHITE,
                    border: border::rounded(36.0),
                    ..Default::default()
                }
            });
            if !self.settling {
                b = b.on_press(on);
            }
            column![b, text(label).size(tokens::FS_UI)].spacing(tokens::S2).align_x(Alignment::Center).into()
        };
        let mut body = column![
            stage,
            container(text(if group { "GROUP CALL" } else { "INCOMING CALL" }).size(tokens::FS_META).font(fonts::SEMIBOLD).color(p.success_text)).padding(iced::Padding { top: tokens::S2, ..Default::default() }),
            text(r.name.as_str()).size(25).line_height(text::LineHeight::Absolute(32.into())).font(fonts::BOLD).style(style::text::strong),
            container(text(r.subtitle()).size(tokens::FS_UI).line_height(text::LineHeight::Absolute(21.into())).style(style::text::muted).align_x(Alignment::Center)).max_width(360),
            pills,
        ]
        .spacing(tokens::S2)
        .align_x(Alignment::Center);
        if let Some(line) = r.in_call_line() {
            let mut faces = row![].spacing(-8.0);
            for m in r.members_in.iter().take(3) {
                faces = faces.push(Avatar::new(&m.root_id, &m.display_name).size(AvatarSize::Sm));
            }
            body = body.push(
                container(row![faces, text(line).size(tokens::FS_UI)].spacing(tokens::S3).align_y(Alignment::Center))
                    .padding([8.0, 14.0])
                    .style(|theme: &Theme| container::Style { background: Some(Background::Color(Palette::of(theme).panel)), border: border::rounded(tokens::R2), ..Default::default() }),
            );
        }
        body = body.push(
            container(row![answer_button(if group { "Ignore" } else { "Decline" }, false, Msg::Decline), answer_button(if group { "Join call" } else { "Answer" }, true, Msg::Answer { video: false })].spacing(tokens::S10))
                .padding(iced::Padding { top: tokens::S4, ..Default::default() }),
        );
        let replies = row(QUICK_REPLIES.iter().map(|t| {
            let mut b = button(container(text(*t).size(tokens::FS_UI)).center_y(Length::Fill)).height(32).padding([0.0, tokens::S3]).style(|theme: &Theme, status| {
                let p = Palette::of(theme);
                let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
                button::Style {
                    background: hovered.then_some(Background::Color(p.hover)),
                    text_color: p.text,
                    border: Border { color: p.border, width: 1.0, radius: tokens::PILL.into() },
                    ..Default::default()
                }
            });
            if !self.settling {
                b = b.on_press(Msg::QuickReply((*t).to_owned()));
            }
            b.into()
        }))
        .spacing(tokens::S2)
        .wrap()
        .align_x(Alignment::Center);
        let line = container(Space::new()).width(Length::Fill).height(1).style(|theme: &Theme| container::Style { background: Some(Background::Color(Palette::of(theme).border)), ..Default::default() });
        body = body.push(
            column![
                line,
                text("CAN\u{2019}T TALK? SEND A QUICK REPLY").size(tokens::FS_META).font(fonts::SEMIBOLD).style(style::text::muted),
                container(replies).center_x(Length::Fill),
            ]
            .spacing(tokens::S3)
            .align_x(Alignment::Center)
            .padding(iced::Padding { top: tokens::S4, ..Default::default() }),
        );
        body = body.push(
            checkbox(self.start_muted)
                .label("Start with my microphone muted")
                .size(18)
                .text_size(tokens::FS_META)
                .on_toggle(Msg::StartMuted)
                .style(style::checkbox::default),
        );
        container(body)
            .width(540)
            .padding(iced::Padding { top: tokens::S8, right: tokens::S8, bottom: tokens::S6, left: tokens::S8 })
            .style(|theme: &Theme| {
                let p = Palette::of(theme);
                container::Style {
                    background: Some(Background::Color(p.chat)),
                    text_color: Some(p.text),
                    border: border::rounded(12.0),
                    shadow: iced::Shadow { color: Color::from_rgba(0.0, 0.0, 0.0, 0.45), offset: iced::Vector::new(0.0, 24.0), blur_radius: 64.0 },
                    snap: true,
                }
            })
            .into()
    }

    fn share_dialog<'a>(&'a self, kit: &'a Kit, d: &'a share::Dialog) -> Element<'a, Msg> {
        let title = if d.live { "Stream settings" } else { "Screen Share" };
        let mut dialog = crate::ui::modal::dialog(title).close(&kit.icons, Msg::CloseShare).wide();
        if d.choosing {
            let tabs = row![
                button(text("Applications")).style(style::button::tab(d.tab == Tab::Windows)).padding([6.0, tokens::S3]).on_press(Msg::ShareTab(Tab::Windows)),
                button(text("Screens")).style(style::button::tab(d.tab == Tab::Screens)).padding([6.0, tokens::S3]).on_press(Msg::ShareTab(Tab::Screens)),
            ]
            .spacing(tokens::S1);
            dialog = dialog.push(tabs);
            let shown = d.shown();
            match &d.sources {
                None => dialog = dialog.push(text("Looking for screens and windows\u{2026}").style(style::text::muted)),
                Some(Err(e)) => dialog = dialog.push(text(e.as_str()).style(style::text::muted)),
                Some(Ok(list)) if !list.is_empty() && shown.is_empty() => {
                    dialog = dialog.push(text(if d.tab == Tab::Windows { "No windows to share." } else { "No screens to share." }).style(style::text::muted))
                }
                Some(Ok(_)) => {}
            }
            let cells: Vec<Element<'a, Msg>> = shown
                .into_iter()
                .map(|(i, s)| {
                    let thumb: Element<'a, Msg> = match d.thumbs.get(i).and_then(Option::as_ref) {
                        Some(h) => image(h.clone()).width(Length::Fill).height(150).into(),
                        None => container(kit.icons.view(Icon::Monitor, 24.0, kit.palette().muted)).center_x(Length::Fill).center_y(150).into(),
                    };
                    let thumb = container(thumb).width(Length::Fill).style(|_| container::Style { background: Some(Background::Color(Color::BLACK)), border: border::rounded(6.0), ..Default::default() });
                    button(column![thumb, text(share::Dialog::label(s)).size(tokens::FS_SM)].spacing(tokens::S1)).width(Length::Fill).padding(tokens::S1).style(style::button::ghost).on_press(Msg::SharePick(i)).into()
                })
                .collect();
            let mut grid = column![].spacing(tokens::S2);
            let mut cells = cells.into_iter();
            loop {
                let (Some(a), b) = (cells.next(), cells.next()) else { break };
                grid = grid.push(row![a, b.unwrap_or_else(|| Space::new().width(Length::Fill).into())].spacing(tokens::S2));
            }
            dialog = dialog.push(scrollable(grid).height(320));
            dialog = dialog.action(match &d.source {
                Some(_) => button(text("Back")).style(style::button::outline).padding([10.0, tokens::S5]).on_press(Msg::ShareChoose(false)),
                None => button(text("Cancel")).style(style::button::outline).padding([10.0, tokens::S5]).on_press(Msg::CloseShare),
            });
            return dialog.into();
        }
        let what = row![
            kit.icons.view(Icon::Monitor, 16.0, kit.palette().text_strong),
            container(text(d.source.as_ref().map_or("Your screen", |s| s.name.as_str()))).width(Length::Fill),
            button(text("Change").size(tokens::FS_SM)).style(style::button::outline).padding([4.0, tokens::S3]).on_press(Msg::ShareChoose(true)),
        ]
        .spacing(tokens::S2)
        .align_y(Alignment::Center);
        let note = match (&d.sound_failed, d.sound_available) {
            (Some(e), _) => e.clone(),
            (None, Some(false)) => "Not available on this system. People hear your microphone only.".into(),
            _ => "What other apps play. The call\u{2019}s own voices are left out.".into(),
        };
        let mut sound = checkbox(d.sound).label("Share your computer\u{2019}s sound").style(style::checkbox::default);
        if d.sound_available != Some(false) {
            sound = sound.on_toggle(Msg::ShareSound);
        }
        dialog = dialog.push(column![section_title("WHAT YOU\u{2019}RE STREAMING"), container(what).padding([tokens::S2, tokens::S3]).style(style::container::card), sound, text(note).size(tokens::FS_META).style(style::text::muted)].spacing(tokens::S1));
        dialog = dialog.push(column![section_title("STREAMING TO"), container(row![kit.icons.view(Icon::Volume2, 16.0, kit.palette().text_strong), text(self.call_name())].spacing(tokens::S2)).padding([tokens::S2, tokens::S3]).width(Length::Fill).style(style::container::card)].spacing(tokens::S1));
        let s = self.share_settings;
        let presets: Vec<String> = {
            let mut v: Vec<String> = share::PRESETS.iter().map(|p| p.0.to_owned()).collect();
            if s.preset() == "Custom" {
                v.push("Custom".into());
            }
            v
        };
        let segments = |label: &'static str, options: &'static [(u32, &'static str)], value: u32, on: fn(u32) -> Msg| -> Element<'a, Msg> {
            let buttons = row(options.iter().map(|(v, t)| {
                button(container(text(*t).size(tokens::FS_META).font(fonts::SEMIBOLD)).center_x(Length::Fill))
                    .width(Length::Fill)
                    .padding([8.0, 4.0])
                    .style(if *v == value { style::button::primary } else { style::button::secondary })
                    .on_press(on(*v))
                    .into()
            }));
            column![section_title(label), buttons].spacing(tokens::S1).width(Length::Fill).into()
        };
        let quality = column![
            pick_list(presets, Some(s.preset().to_owned()), Msg::SharePreset),
            row![segments("RESOLUTION", &share::HEIGHTS, s.height, Msg::ShareHeight), segments("FRAME RATE", &share::RATES, s.fps, Msg::ShareFps)].spacing(tokens::S3),
            row![section_title("BITRATE"), Space::new().width(Length::Fill), text(s.bitrate_label()).size(tokens::FS_META).style(style::text::muted)],
            slider(share::BITRATE_MIN..=share::BITRATE_MAX, s.kbps, Msg::ShareKbps).step(share::BITRATE_STEP),
            text("A slow connection lowers the frame rate first, so text stays sharp. Your computer may not reach 60 fps at high resolutions.").size(tokens::FS_META).style(style::text::muted),
        ]
        .spacing(tokens::S3);
        dialog = dialog.push(column![section_title("STREAM QUALITY"), container(quality).padding(tokens::S3).style(style::container::card)].spacing(tokens::S1));
        if d.live {
            dialog = dialog.action(button(text("Done")).style(style::button::primary).padding([10.0, tokens::S5]).on_press(Msg::CloseShare));
        } else {
            dialog = dialog.action(button(text("Back")).style(style::button::outline).padding([10.0, tokens::S5]).on_press(Msg::ShareChoose(true)));
            let mut go = button(text("Go Live")).style(style::button::primary).padding([10.0, tokens::S5]);
            if d.source.is_some() {
                go = go.on_press(Msg::GoLive);
            }
            dialog = dialog.action(go);
        }
        dialog.into()
    }

    // ----- The lobby -----

    fn lobby<'a>(&'a self, cx: &Cx<'a>, kit: &'a Kit) -> Element<'a, Msg> {
        let Some(info) = self.live.as_ref().and_then(|(_, q)| q.value()) else { return Space::new().into() };
        let Some(live) = &info.live else { return Space::new().into() };
        let p = kit.palette();
        let minutes = (self.now_ms.saturating_sub(live.started_ms) as f64 / 60_000.0).round().max(1.0) as u64;
        let started = if live.started_by.is_empty() { if info.group { "Someone".to_owned() } else { info.name.clone() } } else { live.started_by.clone() };
        let subtitle = if info.group {
            format!("{started} started a voice call {minutes} minutes ago. {} of the group\u{2019}s {} members are in.", live.participants.len(), info.members)
        } else {
            format!("{started} started a voice call {minutes} minutes ago.")
        };

        // `LobbyHeader`: the conversation's face and name, the member count, the pills and Join.
        let face: Element<'a, Msg> = if info.group {
            let mut faces = live.participants.iter().map(|x| (x.root_id.as_str(), x.display_name.as_str())).chain(live.not_in.iter().map(|x| (x.root_id.as_str(), x.display_name.as_str())));
            let mut layers: Vec<Element<'a, Msg>> = vec![Space::new().width(32).height(32).into()];
            if let Some((r, n)) = faces.next() {
                layers.push(iced::widget::pin(Avatar::new(r, n).custom_px(20.0, 7.0)).into());
            }
            if let Some((r, n)) = faces.next() {
                let ring = container(Avatar::new(r, n).custom_px(20.0, 7.0)).padding(2).style(|theme: &Theme| container::Style {
                    background: Some(Background::Color(Palette::of(theme).chat)),
                    border: border::rounded(12.0),
                    ..Default::default()
                });
                // `right-0 bottom-0` with a 2 px ring outside the face.
                layers.push(iced::widget::pin(ring).x(10.0).y(10.0).into());
            }
            stack(layers).into()
        } else {
            let peer = match cx.route {
                crate::store::Route::Dm { peer } => peer.as_str(),
                _ => "",
            };
            Avatar::new(peer, info.name.as_str()).size(AvatarSize::Sm).into()
        };
        let mut title = row![face, text(info.name.as_str()).size(tokens::FS_BODY).font(fonts::SEMIBOLD).style(style::text::strong).wrapping(text::Wrapping::None)]
            .spacing(tokens::S2)
            .align_y(Alignment::Center);
        if info.group {
            title = title.push(text(format!("{} member{}", info.members, if info.members == 1 { "" } else { "s" })).size(tokens::FS_META).style(style::text::muted));
            title = title.push(ok_pill(None, "Members only".into()));
        }
        let dot = container(Space::new()).width(8).height(8).style(|theme: &Theme| container::Style {
            background: Some(Background::Color(Palette::of(theme).success)),
            border: border::rounded(4.0),
            ..Default::default()
        });
        let since = clock_label(live.started_ms);
        title = title.push(ok_pill(Some(dot.into()), if since.is_empty() { "Call in progress".into() } else { format!("Call in progress \u{b7} {since}") }));
        let join = button(container(text("Join").size(tokens::FS_UI).font(fonts::SEMIBOLD)).center_y(Length::Fill)).height(32).padding([0.0, tokens::S4]).style(success_button).on_press(Msg::JoinLive);
        let header = header_bar(title.into(), Some(container(join).center_y(32).into()));

        let face: Element<'a, Msg> = match self.self_camera.as_ref().filter(|_| self.lobby_camera) {
            Some(h) => image(h.clone()).width(Length::Fill).height(Length::Fill).into(),
            None => {
                let (root, name) = self.me().unwrap_or(("", "?"));
                container(column![Avatar::new(root, name).size(AvatarSize::Xl), text(if self.lobby_camera { "Starting your camera" } else { "Your camera is off" }).size(tokens::FS_META).style(style::text::muted)].spacing(tokens::S2).align_x(Alignment::Center))
                    .center(Length::Fill)
                    .into()
            }
        };
        let lit = meter_bars(self.level.map(|l| l.db), self.lobby_mic_on);
        let meter = row((0..METER_BARS).map(|i| {
            let on = i < lit;
            let color = if !on { p.elevated } else if i >= 12 { Color::from_rgb8(0xe0, 0xa0, 0x30) } else { p.success };
            container(Space::new()).width(6).height(if on { 12 } else { 6 }).style(move |_| container::Style { background: Some(Background::Color(color)), border: border::rounded(1.0), ..Default::default() }).into()
        }))
        .spacing(2)
        .height(14)
        .align_y(Alignment::Center);
        // The preview's own small ghost buttons (`size="icon"`, 16 px glyphs), not the call's round controls.
        let small = |icon: Icon, label: &'static str, on: Option<Msg>| -> Element<'a, Msg> {
            let b = button(container(kit.icons.view(icon, tokens::ICON_SM, p.text)).center(Length::Fill)).width(tokens::HIT).height(tokens::HIT).padding(0).style(style::button::icon).on_press_maybe(on);
            tip(b, label, TipPosition::Top)
        };
        let mic = small(if self.lobby_mic_on { Icon::Mic } else { Icon::MicOff }, if self.lobby_mic_on { "Mute" } else { "Unmute" }, Some(Msg::LobbyMic));
        let cam_on = !self.tor() || self.lobby_camera;
        let cam = small(
            if self.lobby_camera { Icon::Video } else { Icon::VideoOff },
            if !cam_on { TOR_NO_VIDEO } else if self.lobby_camera { "Turn Off Camera" } else { "Turn On Camera" },
            cam_on.then_some(Msg::LobbyCamera),
        );
        let note_badge = container(text("Only you can see this preview").size(11).font(fonts::SEMIBOLD).color(Color::WHITE).line_height(text::LineHeight::Absolute(16.into())))
            .padding([4.0, 8.0])
            .style(|_| container::Style { background: Some(Background::Color(Color::from_rgba(0.0, 0.0, 0.0, 0.6))), border: border::rounded(4.0), ..Default::default() });
        let preview = stack![
            container(face).width(Length::Fill).height(300).style(|_| container::Style { background: Some(Background::Color(Color::from_rgb8(0x0f, 0x10, 0x12))), border: border::rounded(10.0), ..Default::default() }),
            container(note_badge).padding(tokens::S3),
            container(cam).align_right(Length::Fill).align_top(Length::Fill).padding(tokens::S3),
            container(row![meter, Space::new().width(Length::Fill), mic].align_y(Alignment::Center)).align_bottom(Length::Fill).padding(tokens::S3),
        ]
        .height(300);
        let devices: Element<'a, Msg> = match &self.devices {
            Some(d) => {
                let field = |label: &'static str, list: &'a [dissent_app::voice::DeviceEntry], chosen: &'a Option<String>, on: fn(String) -> Msg| -> Element<'a, Msg> {
                    let mut options = vec![SYSTEM_DEFAULT.to_owned()];
                    options.extend(list.iter().map(|e| e.name.clone()));
                    let select = pick_list(options, Some(chosen.clone().unwrap_or_else(|| SYSTEM_DEFAULT.to_owned())), on)
                        .width(Length::Fill)
                        .text_size(tokens::FS_UI)
                        .padding([8.0, tokens::S3])
                        .style(select_style);
                    column![section_title(label), select].spacing(tokens::S1).into()
                };
                container(column![field("MICROPHONE", &d.inputs, &d.input, Msg::ChooseInput), field("SPEAKER", &d.outputs, &d.output, Msg::ChooseOutput)].spacing(tokens::S4))
                    .center_y(300)
                    .into()
            }
            None => Space::new().into(),
        };
        let note = "End-to-end encrypted. You\u{2019}ll connect directly to everyone in the call.";
        let mut body = column![
            text("Join the call?").size(25).line_height(text::LineHeight::Absolute(32.into())).font(fonts::BOLD).style(style::text::strong),
            text(subtitle).size(tokens::FS_UI).line_height(text::LineHeight::Absolute(21.into())).style(style::text::muted),
            row![container(preview).width(Length::FillPortion(13)), container(devices).width(Length::FillPortion(10))].spacing(tokens::S4),
            container(row![kit.icons.view(Icon::ShieldCheck, 16.0, p.success_text), text(note).size(tokens::FS_UI).style(style::text::muted)].spacing(tokens::S2))
                .padding([12.0, tokens::S4])
                .width(Length::Fill)
                .style(|theme: &Theme| container::Style { background: Some(Background::Color(Palette::of(theme).panel)), border: border::rounded(tokens::R2), ..Default::default() }),
        ]
        .spacing(tokens::S4)
        .max_width(760.0 - 2.0 * tokens::S6);
        if self.tor() {
            body = body.push(text(TOR_CALL_NOTE).size(tokens::FS_UI).color(p.warn));
        }
        body = body.push(
            row![
                button(container(text("Not now").size(tokens::FS_UI)).center_y(Length::Fill)).style(style::button::ghost).height(40).padding([0.0, tokens::S4]).on_press(Msg::LobbyDismiss),
                Space::new().width(Length::Fill),
                text(format!("{} \u{b7} {}", if self.lobby_mic_on { "Mic on" } else { "Mic off" }, if self.lobby_camera { "camera on" } else { "camera off" })).size(tokens::FS_META).style(style::text::muted),
                button(container(text("Join call").size(tokens::FS_UI).font(fonts::SEMIBOLD)).center(Length::Fill)).width(120).height(40).padding([0.0, tokens::S4]).style(success_button).on_press(Msg::JoinLive),
            ]
            .spacing(tokens::S3)
            .align_y(Alignment::Center),
        );
        let page = scrollable(container(body).padding([tokens::S8, tokens::S6]).center_x(Length::Fill)).height(Length::Fill);
        column![header, page].into()
    }

    /// The right column's content for the open place, in place of the member list: the lobby's roster
    /// (`LobbyRoster`) beside a live call this device is not in, and the call's details (`CallDetails`) beside a
    /// voice channel's call. `None` elsewhere.
    pub fn right_panel<'a>(&'a self, route: &crate::store::Route, kit: &'a Kit) -> Option<Element<'a, Msg>> {
        let card = match self.board(route, false)? {
            Board::Lobby => self.lobby_roster(kit),
            Board::Call => self.call().filter(|c| c.scope == CallScope::Channel && !self.fullscreen).map(|c| self.details(c)),
            _ => None,
        }?;
        Some(crate::ui::right_column(card, tokens::RIGHT_W))
    }

    fn lobby_roster<'a>(&'a self, kit: &'a Kit) -> Option<Element<'a, Msg>> {
        let _ = kit;
        let live = self.live.as_ref().and_then(|(_, q)| q.value())?.live.as_ref()?;
        let heading = |t: String| text(t).size(tokens::FS_META).font(fonts::SEMIBOLD).style(style::text::muted);
        let person = |root: &'a str, name: &'a str, detail: Option<&'static str>| -> Element<'a, Msg> {
            let mut words = column![text(name).size(tokens::FS_UI).font(fonts::SEMIBOLD).style(style::text::strong)];
            if let Some(d) = detail {
                words = words.push(text(d).size(tokens::FS_META).style(style::text::muted));
            }
            row![Avatar::new(root, name).size(AvatarSize::Sm), words].spacing(tokens::S3).align_y(Alignment::Center).into()
        };
        let mut col = column![row![
            heading(format!("IN THE CALL \u{2014} {}", live.participants.len())),
            Space::new().width(Length::Fill),
            text(clock_label(live.started_ms)).size(tokens::FS_META).font(fonts::MONO).style(style::text::muted),
        ]
        .align_y(Alignment::Center)]
        .spacing(tokens::S3);
        let mut people = column![].spacing(tokens::S2);
        for x in &live.participants {
            let state = if x.speaking { "Speaking" } else if x.muted { "Mic off" } else { "Listening" };
            people = people.push(person(&x.root_id, &x.display_name, Some(state)));
        }
        col = col.push(people);
        if !live.not_in.is_empty() {
            col = col.push(container(heading(format!("NOT IN THE CALL \u{2014} {}", live.not_in.len()))).padding(iced::Padding { top: tokens::S3, ..Default::default() }));
            let mut rest = column![].spacing(tokens::S2);
            for m in &live.not_in {
                rest = rest.push(person(&m.root_id, &m.display_name, None));
            }
            col = col.push(rest);
        }
        Some(scrollable(container(col).padding(tokens::S4).width(Length::Fill)).height(Length::Fill).into())
    }

    /// `CallDetails`: who forwards the call and the backup, the quality and the encryption, each a section over a
    /// 1 px line, under a 48 px title.
    fn details<'a>(&'a self, call: &'a CallView) -> Element<'a, Msg> {
        let (forwarder, backup, volunteer) = route_parties(call);
        let line = || container(Space::new()).width(Length::Fill).height(1).style(|theme: &Theme| container::Style { background: Some(Background::Color(Palette::of(theme).border)), ..Default::default() });
        let section = |title: &'static str, body: String| -> Element<'a, Msg> {
            column![
                container(column![
                    text(title.to_uppercase()).size(tokens::FS_META).font(fonts::SEMIBOLD).style(style::text::muted),
                    text(body).size(tokens::FS_SM).line_height(text::LineHeight::Absolute(19.into())),
                ].spacing(tokens::S1))
                .padding([tokens::S3, tokens::S4]),
                line(),
            ]
            .into()
        };
        let mut col = column![].spacing(2);
        if let Some(f) = forwarder {
            col = col.push(section(
                "Forwarded by",
                if volunteer { format!("{f} \u{b7} not in the call, helping forward this server\u{2019}s calls") } else { format!("{f} \u{b7} chosen automatically for a strong, wired connection") },
            ));
        }
        if let Some(b) = backup {
            col = col.push(section("Backup", format!("{b} \u{b7} connected and ready to take over")));
        }
        let q = &call.quality;
        col = col.push(section(
            "Quality",
            format!(
                "{} \u{b7} {:.1}% loss \u{b7} {} ms jitter{}",
                q.rtt_ms.map_or_else(|| "No round trip yet".into(), |r| format!("{} ms round trip", r.round())),
                q.loss_pct,
                q.jitter_ms.round(),
                if q.flagged > 0 { format!(" \u{b7} {} frames flagged", q.flagged) } else { String::new() }
            ),
        ));
        col = col.push(section("Encryption", "Streams are sealed on each device. A forwarder passes them on and can\u{2019}t open them.".into()));
        if forwarder.is_some() {
            col = col.push(section("What the forwarder sees", "Who is speaking and how loudly, so it can pick the active speakers. Never what is said.".into()));
        }
        let title = container(text("Call details").size(tokens::FS_SM).font(fonts::SEMIBOLD).style(style::text::strong)).padding([0.0, tokens::S4]).height(48).center_y(48);
        column![title, line(), scrollable(container(col).padding(iced::Padding { top: 0.0, right: tokens::S2, bottom: tokens::S2, left: tokens::S2 })).height(Length::Fill)].into()
    }

    // ----- Elsewhere in the shell -----

    /// The call bar for the bottom of the sidebar, while this device is in a call or joining one: where the call is
    /// (pressing it goes there), how long it has run, push-to-talk, and mute, deafen and leave.
    pub fn mini_bar<'a>(&'a self, kit: &'a Kit) -> Option<Element<'a, Msg>> {
        // The user panel's voice strip (`VoiceStrip` in `user-bar.tsx`): 60 px, the state and where, and Disconnect.
        let p = kit.palette();
        let call = self.call();
        if call.is_none() && self.joining.is_none() {
            return None;
        }
        let (status, color) = if call.is_some() { ("Voice connected", p.success_text) } else { ("Connecting", p.warn) };
        let place = match call {
            Some(c) if c.scope == CallScope::Channel => {
                let community = c.community_name.as_deref().unwrap_or("");
                if community.is_empty() { self.call_name() } else { format!("{} \u{b7} {community}", self.call_name()) }
            }
            _ => self.call_name(),
        };
        let target = self.connection.as_ref().or(self.joining.as_ref().map(|(p, _)| p)).map(Place::route);
        let words = column![
            text(status).size(tokens::FS_SM).font(fonts::SEMIBOLD).color(color),
            text(place).size(tokens::FS_META).style(style::text::muted).wrapping(text::Wrapping::None),
        ];
        let mut name = button(words).padding(0).width(Length::Fill).style(plain_style);
        if let Some(route) = target {
            name = name.on_press(Msg::Out(super::Out::Navigate(route)));
        }
        let mut r = row![name].spacing(tokens::S2).align_y(Alignment::Center);
        if let Some(key) = self.env.as_ref().and_then(|e| e.ptt_key.as_deref()).filter(|_| call.is_some()) {
            r = r.push(tip(crate::ui::pill(key, if self.ptt_held { crate::ui::Pill::Success } else { crate::ui::Pill::Neutral }), "Push to talk", TipPosition::Top));
        }
        if call.is_some() {
            let leave = button(container(kit.icons.view(Icon::PhoneOff, tokens::ICON, p.danger_text)).center(Length::Fill))
                .width(tokens::HIT)
                .height(tokens::HIT)
                .padding(0)
                .style(style::button::icon)
                .on_press(Msg::Leave);
            r = r.push(tip(leave, "Disconnect", TipPosition::Top));
        }
        Some(container(r).padding(iced::Padding { top: 0.0, right: tokens::S2, bottom: 0.0, left: tokens::S4 }).height(60).center_y(60).width(Length::Fill).into())
    }

    /// The voice channels of the open server for the sidebar, each with the people in it. You are listed first,
    /// once, in the channel you are in or joining, as soon as you press it.
    pub fn voice_channels<'a>(&'a self, community: &'a str, channels: &'a [VoiceChannelView], kit: &'a Kit) -> Element<'a, Msg> {
        let p = kit.palette();
        let call = self.call();
        let rows = channels.iter().map(|ch| {
            let place = Place::Channel { community: community.to_owned(), channel: ch.id.clone() };
            let joining = self.joining().is_some_and(|j| *j == place);
            let connected = call.is_some_and(|c| c.scope == CallScope::Channel) && self.connection.as_ref() == Some(&place);
            let head = button(row![kit.icons.view(Icon::Volume2, 18.0, p.muted), text(ch.name.as_str())].spacing(tokens::S2).align_y(Alignment::Center))
                .width(Length::Fill)
                .padding([6.0, tokens::S2])
                .style(style::button::row(connected))
                .on_press(Msg::JoinChannel { community: community.to_owned(), channel: ch.id.clone(), name: ch.name.clone() });
            let mut col = column![head].spacing(2);
            let me = self.me();
            if connected || joining {
                if let Some((root, name)) = me {
                    col = col.push(self.voice_person(kit, root, name, call.is_some_and(|c| c.self_speaking) && connected, self.muted(), self.deafened(), self.screen(), joining));
                }
            }
            for person in ch.participants.iter().filter(|x| me.is_none_or(|(m, _)| m != x.root_id)) {
                let live: Option<&ParticipantView> = call.filter(|_| connected).and_then(|c| c.participants.iter().find(|x| x.root_id == person.root_id));
                col = col.push(self.voice_person(
                    kit,
                    &person.root_id,
                    &person.display_name,
                    live.is_some_and(|x| x.speaking),
                    live.map_or(person.muted, |x| x.muted),
                    live.map_or(person.deafened, |x| x.deafened),
                    live.is_some_and(|x| x.screen),
                    false,
                ));
            }
            col.into()
        });
        column(rows).spacing(2).into()
    }

    #[allow(clippy::too_many_arguments)]
    fn voice_person<'a>(&'a self, kit: &'a Kit, root: &'a str, name: &'a str, speaking: bool, muted: bool, deafened: bool, live: bool, faded: bool) -> Element<'a, Msg> {
        let p = kit.palette();
        let mut r = row![Avatar::new(root, name).size(AvatarSize::Sm).speaking(speaking), container(text(name).size(tokens::FS_SM).color(if faded { p.faint } else { p.text })).width(Length::Fill)]
            .spacing(tokens::S2)
            .align_y(Alignment::Center);
        if live {
            r = r.push(live_badge());
        }
        if muted {
            r = r.push(kit.icons.view(Icon::MicOff, 14.0, p.muted));
        }
        if deafened {
            r = r.push(kit.icons.view(Icon::Headphones, 14.0, p.danger_text));
        }
        container(r).padding(iced::Padding { top: 2.0, right: tokens::S2, bottom: 2.0, left: 32.0 }).into()
    }

    /// The pop-out window's view: one shared screen, whole, on black.
    pub fn stream_window<'a>(&'a self, kit: &'a Kit, video: Option<&'a VideoHub>) -> Element<'a, Msg> {
        let Some(popout) = &self.popout else { return Space::new().into() };
        let picture: Element<'a, Msg> = video.and_then(|v| v.tile(&StreamKey::screen(&popout.root_id))).map_or_else(
            || container(text("This stream can\u{2019}t be shown here. Close this window to watch it in the call.").color(Color::WHITE)).center(Length::Fill).into(),
            |t| t.fit(Fit::Contain).view(),
        );
        let picture = sensor(container(picture).width(Length::Fill).height(Length::Fill)).on_show(Msg::PopoutSize).on_resize(Msg::PopoutSize);
        let tools = row![
            stage_button(kit, if popout.on_top { Icon::PinOff } else { Icon::Pin }, if popout.on_top { "Stop staying on top" } else { "Stay on top" }, Msg::PopoutOnTop),
            stage_button(kit, if popout.fullscreen { Icon::Minimize } else { Icon::Maximize }, if popout.fullscreen { "Exit full screen" } else { "Full screen" }, Msg::PopoutFullscreen),
        ]
        .spacing(6);
        let layers = stack![
            container(picture).width(Length::Fill).height(Length::Fill).style(|_| container::Style { background: Some(Background::Color(Color::BLACK)), ..Default::default() }),
            container(badge(row![kit.icons.view(Icon::Monitor, 14.0, Color::WHITE), text(popout.name.as_str()).size(tokens::FS_CAPTION)].spacing(6))).align_bottom(Length::Fill).align_left(Length::Fill).padding(10),
            container(tools).align_top(Length::Fill).align_right(Length::Fill).padding(10),
        ];
        mouse_area(layers).on_double_click(Msg::PopoutFullscreen).into()
    }

    /// The pop-out window's title.
    pub fn stream_window_title(&self) -> String {
        self.popout.as_ref().map_or_else(|| "Stream".into(), |p| format!("{}\u{2019}s screen", p.name))
    }
}

/// The forwarder and the backup of a call: a member outside the call who forwards it (`volunteer`), or the
/// participant the engine flags as forwarding.
fn route_parties(call: &CallView) -> (Option<&str>, Option<&str>, bool) {
    if let Some(f) = call.forwarded_by.as_deref() {
        return (Some(f), None, true);
    }
    (call.participants.iter().find(|p| p.forwarder).map(|p| p.display_name.as_str()), None, false)
}

fn quality_line(call: &CallView) -> String {
    let q = &call.quality;
    format!("{} ms \u{b7} {:.1}% loss \u{b7} {} ms jitter", q.rtt_ms.map_or_else(|| "\u{2014}".into(), |r| r.round().to_string()), q.loss_pct, q.jitter_ms.round())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_meter_lights_with_the_level_and_not_when_muted() {
        assert_eq!(meter_bars(None, true), 0);
        assert_eq!(meter_bars(Some(-100.0), true), 0);
        assert_eq!(meter_bars(Some(-10.0), true), METER_BARS);
        assert_eq!(meter_bars(Some(-45.0), true), 8);
        assert_eq!(meter_bars(Some(-10.0), false), 0);
    }
}
