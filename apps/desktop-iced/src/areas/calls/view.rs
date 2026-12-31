//! The call area's views: the call screen (`call-body.tsx`, `screen-stage.tsx`, `dm-call-split.tsx`), the ringing
//! dialog (`incoming.tsx`), the share dialog (`share-dialog.tsx`), the lobby (`lobby.tsx`), the pop-out
//! (`stream-window.tsx`), the call bar and the sidebar's voice rows.

use dissent_core::{CallScope, CallView, ParticipantView, VoiceChannelView};
use iced::widget::text::{self, Wrapping};
use iced::widget::{column, container, image, mouse_area, row, scrollable, sensor, stack, Space};
use iced::{Alignment, Element, Length, Size};

use super::layout::{self, Arrangement, Main, Strip};
use super::ringing::QUICK_REPLIES;
use super::share::{self, Tab};
use super::{kind_of, Board, Ended, Msg, Place, State, Toggle, ALONE_AFTER_MS, TOR_CALL_NOTE, TOR_NO_VIDEO};
use dissent_ui_model::call_end::{self, CallKind};
use crate::areas::Cx;
use crate::ui::atoms::avatar::hue_of;
use crate::ui::atoms::{
    self, btn, btn_icon, btn_sm, button_with, checkbox, headline, label, lh, live_badge, overlay_button, rich, round_button, select, select_rail, separator, slider, span, surface, tag, tip, Badge, ButtonKind, LabelScale, Pill, Round, Scale, Surface, TagSize,
    TipPosition, Tone, Typeset, Weight,
};
use crate::ui::molecules::{notice_strip, search_field, NoticeTone};
use crate::ui::organisms::{header_bar, Layer};
use crate::ui::templates::Pane;
use crate::ui::palette::{self, ON_MEDIA};
use crate::ui::{tokens, Avatar, AvatarSize, Icon, Kit};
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

fn tile_bg(root: &str) -> iced::Color {
    palette::tile_color(hue_of(root))
}

/// A label over a video, white on black.
fn badge<'a>(content: impl Into<Element<'a, Msg>>) -> Element<'a, Msg> {
    atoms::badge(content, Badge::Overlay)
}

/// A dark 32 px button over a shared screen, with its tooltip under it.
fn stage_button<'a>(kit: &'a Kit, icon: Icon, label: &'static str, on: Msg) -> Element<'a, Msg> {
    tip(overlay_button(&kit.icons, icon, on), label, TipPosition::Bottom)
}

/// A round control of the call: elevated, or tinted red while pressed. `None` greys it out and its tooltip says why.
fn control<'a>(kit: &'a Kit, icon: Icon, label: &'static str, pressed: bool, on: Option<Msg>, disabled_reason: Option<&'static str>) -> Element<'a, Msg> {
    let disabled = on.is_none();
    let b = round_button(&kit.icons, icon, on, Round::Plain { pressed }, CONTROL, CONTROL);
    tip(b, if disabled { disabled_reason.unwrap_or(label) } else { label }, TipPosition::Top)
}

/// The call's header in the chat header's place (`CallHeader`, `.chat-header`): the speaker, the name, the count and
/// the end-to-end pill, 56 px tall over a 1 px border.
fn call_header<'a>(kit: &'a Kit, name: impl text::IntoFragment<'a>, meta: String, search: &'a str) -> Element<'a, Msg> {
    let title = row![
        kit.icons.view(Icon::Volume2, tokens::ICON_LG, kit.palette().muted),
        label(name, Scale::Body).weight(Weight::Semibold).tone(Tone::Strong).wrapping(Wrapping::None),
        label(meta, Scale::Meta).tone(Tone::Muted),
        encrypted_pill(kit),
    ]
    .spacing(tokens::S2)
    .align_y(Alignment::Center);
    header_bar(title.into(), Some(search_field(&kit.icons, "Search", search, Msg::Search)))
}

/// `.pill.ok` "End-to-end encrypted" with its lock.
fn encrypted_pill<'a>(kit: &'a Kit) -> Element<'a, Msg> {
    ok_pill(Some(kit.icons.view(Icon::Lock, 12.0, kit.palette().success_text).into()), "End-to-end encrypted".into())
}

/// `.pill.ok`: 22 px, success tint, 11 px semibold, with an optional leading mark.
fn ok_pill<'a>(mark: Option<Element<'a, Msg>>, label: String) -> Element<'a, Msg> {
    tag(mark, label, Pill::Success, TagSize::Md)
}

/// The time of day `ms` fell on, as the web UI's `clockLabel` ("10:08 AM"); empty for no time.
fn clock_label(ms: u64) -> String {
    use chrono::TimeZone;
    if ms == 0 {
        return String::new();
    }
    chrono::Local.timestamp_millis_opt(ms as i64).single().map_or_else(String::new, |t| t.format("%-I:%M %p").to_string())
}

fn section_title<'a>(t: &'a str) -> Element<'a, Msg> {
    label(t, Scale::Meta).weight(Weight::Semibold).tone(Tone::Muted).into()
}

impl State {
    /// The name of the open call: the voice channel, the person, or the group.
    pub fn call_name(&self) -> String {
        let Some(call) = self.call() else {
            return self.joining.as_ref().map_or_else(String::new, |(_, n)| n.clone());
        };
        match call.scope {
            CallScope::Channel => call.channel_name.as_ref().map_or_else(|| "Voice channel".into(), |n| format!("#{n}")),
            CallScope::Dm => call.participants.first().map(|p| p.display_name.clone()).or_else(|| self.live_name()).or_else(|| call.peer_name.clone()).unwrap_or_else(|| "Direct call".into()),
            CallScope::Group => self.group_name.clone().or_else(|| self.live_name()).unwrap_or_else(|| "Group call".into()),
        }
    }

    pub(super) fn live_name(&self) -> Option<String> {
        self.live.as_ref().and_then(|(_, q)| q.value()).map(|l| l.name.clone()).filter(|n| !n.is_empty())
    }

    // ----- The main column -----

    /// The main column for the open place: the call screen, the lobby, a joining or idle voice channel, or `chat`
    /// unchanged. `voice_channel` is the route's channel's name when it is a voice channel. For a direct or group
    /// call, `chat` goes below the stage. The board's header comes apart from its body, so the shell spans it over the
    /// right column.
    pub fn pane<'a, M: Clone + 'a>(
        &'a self,
        cx: &Cx<'a>,
        kit: &'a Kit,
        video: Option<&'a VideoHub>,
        voice_channel: Option<&'a str>,
        chat: Pane<'a, M>,
        map: fn(Msg) -> M,
    ) -> Pane<'a, M> {
        let Some(board) = self.board(cx.route, voice_channel.is_some()) else { return chat };
        match board {
            Board::Joining => {
                let name = self.joining.as_ref().map_or("", |(_, n)| n.as_str());
                let line = if name.starts_with('#') { format!("Joining {name}") } else { "Joining the voice channel".into() };
                let body: Element<'a, Msg> = container(
                    column![kit.icons.view(Icon::Volume2, 40.0, kit.palette().faint), label(line, Scale::Body).tone(Tone::Muted)]
                        .spacing(tokens::S2)
                        .align_x(Alignment::Center),
                )
                .center(Length::Fill)
                .into();
                let title = voice_channel.unwrap_or_else(|| name.trim_start_matches('#'));
                Pane::headed(call_header(kit, title, "Joining".into(), &self.search), body).map(map)
            }
            Board::Idle => {
                let name = voice_channel.unwrap_or("");
                let (community, channel) = match cx.route {
                    crate::store::Route::Server { community, channel: Some(channel) } => (community.clone(), channel.clone()),
                    _ => (String::new(), String::new()),
                };
                let join = button_with(label("Join Voice", Scale::Body).weight(Weight::Semibold), ButtonKind::Primary).padding([10.0, tokens::S5]);
                let body: Element<'a, Msg> = column![
                    kit.icons.view(Icon::Volume2, 40.0, kit.palette().faint),
                    label(format!("#{name}"), Scale::Head).weight(Weight::Bold).tone(Tone::Strong),
                    label("No one is talking yet. Join to start the call.", Scale::Body).tone(Tone::Muted),
                ]
                .spacing(tokens::S2)
                .align_x(Alignment::Center)
                .into();
                let idle: Element<'a, Msg> = container(column![body, join.on_press(Msg::JoinChannel { community, channel, name: name.to_owned() })].spacing(tokens::S4).align_x(Alignment::Center))
                    .center(Length::Fill)
                    .into();
                Pane::headed(call_header(kit, name, "No one here".into(), &self.search), idle).map(map)
            }
            Board::Lobby => self.lobby(cx, kit).map(map),
            Board::Ended => {
                let Some(e) = self.ended.as_ref() else { return chat };
                if e.kind == CallKind::Channel {
                    let name = voice_channel.map_or_else(|| e.name.clone(), |n| format!("#{n}"));
                    let body: Element<'a, Msg> = container(ended_card(kit, e)).center(Length::Fill).padding(tokens::S6).into();
                    return Pane::headed(call_header(kit, name.trim_start_matches('#').to_owned(), call_end::title(e.reason).into(), &self.search), body).map(map);
                }
                // A direct or group call: the conversation comes back, with the summary across its top.
                let strip = Element::from(container(ended_strip(kit, e)).padding([tokens::S2, tokens::S4])).map(map);
                Pane { header: chat.header, body: column![strip, container(chat.body).height(Length::Fill)].into() }
            }
            Board::Call => {
                let Some(call) = self.call() else { return chat };
                if self.fullscreen {
                    let full: Element<'a, Msg> = container(self.stage_view(cx, kit, video, false)).padding(tokens::S2).width(Length::Fill).height(Length::Fill).into();
                    return Pane::whole(full.map(map));
                }
                if call.scope == CallScope::Channel {
                    // The channel's header (`CallHeader`), then the stage filling the pane: a voice channel's text is not
                    // shown beside it.
                    let name = call.channel_name.as_deref().or(voice_channel).unwrap_or("");
                    let stage = container(self.stage_view(cx, kit, video, false)).padding(tokens::S2).width(Length::Fill).height(Length::Fill);
                    return Pane::headed(call_header(kit, name, format!("{} in call", call.participants.len() + 1), &self.search), stage).map(map);
                }
                self.split_view(cx, kit, video, chat.into_element(), map)
            }
        }
    }

    fn split_view<'a, M: Clone + 'a>(&'a self, cx: &Cx<'a>, kit: &'a Kit, video: Option<&'a VideoHub>, chat: Element<'a, M>, map: fn(Msg) -> M) -> Pane<'a, M> {
        let compact = self.collapsed;
        let stage = self.stage_view(cx, kit, video, compact).map(map);
        if compact {
            return Pane::headed(self.split_header(kit, map), column![container(stage).padding([tokens::S2, tokens::S2]), container(chat).height(Length::Fill)]);
        }
        let height = self.split_height;
        let stage_px = if height > 0.0 {
            (layout::clamp_split(self.split, height) * (height - layout::DIVIDER_PX).max(0.0)).round()
        } else {
            300.0
        };
        let divider = mouse_area(
            container(surface(Space::new(), Surface::Grip).width(40).height(4))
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
        Pane::headed(self.split_header(kit, map), split)
    }

    /// A direct or group call's header over the split (`CallHeader`): the person or group, the count, the pill. The
    /// chat below goes without its own header (the app passes the chat's body for a call board).
    fn split_header<'a, M: Clone + 'a>(&'a self, kit: &'a Kit, map: fn(Msg) -> M) -> Element<'a, M> {
        let count = self.call().map_or(0, |c| c.participants.len() + 1);
        let name = self.call_name();
        let title = row![
            kit.icons.view(Icon::Volume2, tokens::ICON_LG, kit.palette().muted),
            label(name, Scale::Body).weight(Weight::Semibold).tone(Tone::Strong).wrapping(Wrapping::None),
            label(format!("{count} in call"), Scale::Meta).tone(Tone::Muted),
            encrypted_pill(kit),
        ]
        .spacing(tokens::S2)
        .align_y(Alignment::Center);
        header_bar(title.into(), Some(search_field(&kit.icons, "Search", &self.search, Msg::Search))).map(map)
    }

    /// The stage: the route banner, the tiles and the controls; one strip of avatars and the controls when compact.
    fn stage_view<'a>(&'a self, cx: &Cx<'a>, kit: &'a Kit, video: Option<&'a VideoHub>, compact: bool) -> Element<'a, Msg> {
        let Some(call) = self.call() else { return Space::new().into() };
        let controls = self.controls(kit, call);
        if compact {
            let mut people = row![].spacing(tokens::S2).align_y(Alignment::Center);
            if let Some((root, name)) = self.me() {
                people = people.push(Avatar::new(root, name).size(AvatarSize::Sm).speaking(call.self_speaking));
            }
            for p in &call.participants {
                people = people.push(Avatar::new(&p.root_id, &p.display_name).size(AvatarSize::Sm).speaking(p.speaking));
            }
            return surface(row![container(people).width(Length::Fill), controls].spacing(tokens::S3).align_y(Alignment::Center), Surface::Ink)
                .padding([tokens::S2, tokens::S3])
                .into();
        }
        let plan = self.plan(cx.route);
        let sharing = matches!(plan.arrangement, Arrangement::Stage { main: Main::Screen(_), .. });
        let banner: Element<'a, Msg> = if call.participants.is_empty() && !call.cannot_decrypt {
            self.alone_strip(kit, call)
        } else if sharing && !call.cannot_decrypt {
            Space::new().into()
        } else {
            self.route_banner(kit, call)
        };
        let tiles: Element<'a, Msg> = match &plan.arrangement {
            Arrangement::Hidden => Space::new().width(Length::Fill).height(Length::Fill).into(),
            Arrangement::Grid { cols, tile } => self.grid(kit, video, call, *cols, *tile),
            Arrangement::Stage { main, strip, strip_tile, .. } => self.screen_stage(kit, video, call, main.clone(), strip.clone(), *strip_tile),
        };
        let tiles = sensor(container(tiles).width(Length::Fill).height(Length::Fill)).on_show(Msg::StageSize).on_resize(Msg::StageSize);
        let mut body = column![banner, tiles].spacing(0);
        if self.tor() {
            body = body.push(
                container(row![kit.icons.view(Icon::TriangleAlert, 16.0, kit.palette().warn), label(TOR_CALL_NOTE, Scale::Meta).tone(Tone::Warn)].spacing(tokens::S2))
                    .center_x(Length::Fill),
            );
        }
        body = body.push(container(controls).center_x(Length::Fill).height(80).center_y(80));
        let mut layers: Vec<Element<'a, Msg>> = vec![body.into()];
        if self.stats_open {
            layers.push(container(self.stats(kit, video, call)).align_right(Length::Fill).align_top(Length::Fill).padding(tokens::S3).into());
        }
        surface(stack(layers), Surface::Ink).width(Length::Fill).height(Length::Fill).into()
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
            let stop = round_button(&kit.icons, Icon::MonitorOff, Some(Msg::Toggle(Toggle::Screen)), Round::Danger, CONTROL, CONTROL);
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
            let pill = if self.ptt_held { Pill::Success } else { Pill::Neutral };
            r = r.push(tip(atoms::pill(format!("PTT {key}"), pill), "Push to talk", TipPosition::Top));
        }
        let leave = round_button(&kit.icons, Icon::PhoneOff, Some(Msg::Leave), Round::Danger, 72.0, CONTROL);
        r.push(tip(leave, "Leave call", TipPosition::Top)).into()
    }

    /// While nobody else is in the call: a direct call still ringing, or the strip saying who left and counting down to
    /// the engine's automatic leave.
    fn alone_strip<'a>(&'a self, kit: &'a Kit, call: &'a CallView) -> Element<'a, Msg> {
        let kind = kind_of(call.scope);
        let had_others = self.had_others();
        let name = match kind {
            CallKind::Direct => self.seen.people.first().map(|(_, n)| n.clone()).or_else(|| self.live_name()).unwrap_or_else(|| self.call_name()),
            _ => self.call_name(),
        };
        let n = call_end::alone_notice(kind, &name, had_others, self.alone_ms().unwrap_or(0), ALONE_AFTER_MS);
        let icon = if kind == CallKind::Direct && !had_others { Icon::Phone } else { Icon::User };
        let strip = notice_strip(&kit.icons, icon, NoticeTone::Info, &n.title, n.detail.as_deref(), Vec::new());
        container(strip).padding(iced::Padding { top: tokens::S3, right: tokens::S3, bottom: 0.0, left: tokens::S3 }).into()
    }

    fn route_banner<'a>(&'a self, kit: &'a Kit, call: &'a CallView) -> Element<'a, Msg> {
        let p = kit.palette();
        if call.cannot_decrypt {
            let line = "You can\u{2019}t hear this call: its audio is arriving, and this device can\u{2019}t decrypt it. Try leaving and joining again.";
            return surface(row![kit.icons.view(Icon::TriangleAlert, 20.0, p.danger_text), label(line, Scale::Body).tone(Tone::Danger)].spacing(tokens::S3), Surface::Band)
                .padding([10.0, tokens::S4])
                .width(Length::Fill)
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
        let words: Element<'a, Msg> = rich::<(), Msg>(vec![span(lead, Scale::Ui, Weight::Semibold, Tone::Strong, p), span(rest, Scale::Ui, Weight::Regular, Tone::Muted, p)])
            .width(Length::Fill)
            .into();
        let reading = quality_line(call);
        let banner = row![kit.icons.view(Icon::ShieldCheck, 20.0, p.accent_text), words, label(reading, Scale::Meta).weight(Weight::Mono).tone(Tone::Muted)]
            .spacing(tokens::S3)
            .align_y(Alignment::Center);
        container(surface(banner, Surface::Band).padding([10.0, tokens::S4]).width(Length::Fill)).padding(iced::Padding { top: tokens::S3, right: tokens::S3, bottom: 0.0, left: tokens::S3 }).into()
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
        let mut caption = row![].spacing(6).align_y(Alignment::Center);
        if muted {
            caption = caption.push(kit.icons.view(Icon::MicOff, 14.0, kit.palette().danger_text));
        }
        caption = caption.push(label(if me.is_some() { format!("{name} (you)") } else { name.to_owned() }, Scale::Caption).weight(Weight::Medium));
        let mut layers: Vec<Element<'a, Msg>> = vec![face, container(badge(caption)).align_bottom(Length::Fill).align_left(Length::Fill).padding(10).into()];
        let mut top_right = row![].spacing(6);
        if let Some(p) = person {
            if p.forwarder {
                top_right = top_right.push(badge(label("Forwarding", Scale::Meta)));
            }
            if p.screen {
                top_right = top_right.push(live_badge());
            }
            if p.video_paused && has_picture {
                layers.push(
                    container(badge(row![kit.icons.view(Icon::Pause, 14.0, ON_MEDIA), label("Paused to save bandwidth", Scale::Meta)].spacing(6)))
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
        let tile = surface(stack(layers), Surface::CallTile(bg, speaking)).width(size.width).height(size.height).clip(true);
        let spotlit = matches!(&self.mode, layout::Mode::Spotlight(r) if r == root);
        let on = Msg::Spotlight((!spotlit).then(|| root.to_owned()));
        button_with(tile, ButtonKind::Bare).padding(0).on_press(on).into()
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
                            label(format!("{name}\u{2019}s screen is in its own window."), Scale::Body),
                            button_with(label("Bring it back", Scale::Body), ButtonKind::Secondary).padding([6.0, tokens::S3]).on_press(Msg::BringBack),
                        ]
                        .spacing(tokens::S2)
                        .align_x(Alignment::Center),
                    )
                    .center(Length::Fill)
                    .into()
                } else {
                    self.screen_picture(video, root)
                };
                let who = badge(row![kit.icons.view(Icon::Monitor, 14.0, ON_MEDIA), label(if mine { format!("{name} (you)") } else { name.to_owned() }, Scale::Caption)].spacing(6));
                let mut top_left = row![].spacing(6);
                if let Some(h) = video.and_then(|v| v.stats(&StreamKey::screen(root))).map(|s| s.height).filter(|h| *h > 0) {
                    top_left = top_left.push(badge(label(format!("{h}p"), Scale::Meta).weight(Weight::Semibold)));
                }
                top_left = top_left.push(live_badge());
                let mut tools = row![].spacing(6).align_y(Alignment::Center);
                let sound = call.participants.iter().any(|p| p.root_id == *root && p.screen_audio);
                if sound {
                    let volume = self.volume_of(root);
                    let r = root.clone();
                    let mute = button_with(kit.icons.view(if volume > 0 { Icon::Volume2 } else { Icon::VolumeX }, 16.0, ON_MEDIA), ButtonKind::Bare)
                        .padding(8)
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
                    surface(picture, Surface::Media(tokens::R2)).width(Length::Fill).height(Length::Fill),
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
                        surface(self.screen_picture(video, &root), Surface::Media(tokens::R2)).width(Length::Fill).height(Length::Fill),
                        container(live_badge()).align_top(Length::Fill).align_right(Length::Fill).padding(6),
                        container(badge(label(if mine { "You".to_owned() } else { name.to_owned() }, Scale::Caption))).align_bottom(Length::Fill).align_left(Length::Fill).padding(6),
                    ];
                    button_with(container(inner).width(strip_tile.width).height(strip_tile.height), ButtonKind::Bare).padding(0).on_press(Msg::PickSharer(root)).into()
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
        let mut parts: Vec<Element<'a, Msg>> = vec![label("Call details", Scale::Body).weight(Weight::Semibold).tone(Tone::Strong).into()];
        let mut section = |title: &'static str, body: String| {
            parts.push(column![section_title(title), label(body, Scale::Sm)].spacing(tokens::S1).into());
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
        surface(scrollable(col).height(Length::Shrink), Surface::Menu).width(340).max_height(420).padding(tokens::S3).into()
    }

    // ----- Overlays -----

    /// The dialogs over the app: the share dialog, and the ringing call on top. Pass them to `ui::templates::host`.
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
        let ring = |d: f32, a: f32| -> Element<'a, Msg> { surface(Space::new(), Surface::Ring(a)).width(d).height(d).into() };
        let stage = stack![
            container(ring(200.0, 0.2)).center(200),
            container(ring(170.0, 0.35)).center(200),
            container(faces).center(200),
        ]
        .width(200)
        .height(200);
        let pill = |icon: Option<Icon>, label: String, ok: bool| -> Element<'a, Msg> {
            let mark = icon.map(|i| kit.icons.view(i, 14.0, if ok { p.success_text } else { p.muted }).into());
            tag(mark, label, if ok { Pill::Success } else { Pill::Muted }, TagSize::Lg)
        };
        let mut pills = row![pill(Some(Icon::Lock), "End-to-end encrypted".into(), true)].spacing(tokens::S2);
        if r.verified {
            pills = pills.push(pill(Some(Icon::ShieldCheck), "Safety number verified".into(), true));
        }
        pills = pills.push(pill(None, if group { format!("{} of {} in call", r.in_call, r.total) } else { "Direct call".into() }, false));
        let answer_button = |name: &'static str, accept: bool, on: Msg| -> Element<'a, Msg> {
            let (icon, look) = if accept { (Icon::Phone, Round::Accept) } else { (Icon::PhoneOff, Round::Decline) };
            let b = round_button(&kit.icons, icon, (!self.settling).then_some(on), look, 72.0, 72.0);
            column![b, label(name, Scale::Ui)].spacing(tokens::S2).align_x(Alignment::Center).into()
        };
        let mut body = column![
            stage,
            container(label(if group { "GROUP CALL" } else { "INCOMING CALL" }, Scale::Meta).weight(Weight::Semibold).tone(Tone::Success)).padding(iced::Padding { top: tokens::S2, ..Default::default() }),
            headline(r.name.as_str()),
            container(label(r.subtitle(), Scale::Ui).tone(Tone::Muted).line_height(lh(21.0)).align_x(Alignment::Center)).max_width(360),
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
                surface(row![faces, label(line, Scale::Ui)].spacing(tokens::S3).align_y(Alignment::Center), Surface::Panel)
                    .padding([8.0, 14.0]),
            );
        }
        body = body.push(
            container(row![answer_button(if group { "Ignore" } else { "Decline" }, false, Msg::Decline), answer_button(if group { "Join call" } else { "Answer" }, true, Msg::Answer { video: false })].spacing(tokens::S10))
                .padding(iced::Padding { top: tokens::S4, ..Default::default() }),
        );
        let replies = row(QUICK_REPLIES.iter().map(|t| {
            button_with(container(label(*t, Scale::Ui)).center_y(Length::Fill), ButtonKind::Chip)
                .height(32)
                .padding([0.0, tokens::S3])
                .on_press_maybe((!self.settling).then(|| Msg::QuickReply((*t).to_owned())))
                .into()
        }))
        .spacing(tokens::S2)
        .wrap()
        .align_x(Alignment::Center);
        body = body.push(
            column![
                separator(),
                label("CAN\u{2019}T TALK? SEND A QUICK REPLY", Scale::Meta).weight(Weight::Semibold).tone(Tone::Muted),
                container(replies).center_x(Length::Fill),
            ]
            .spacing(tokens::S3)
            .align_x(Alignment::Center)
            .padding(iced::Padding { top: tokens::S4, ..Default::default() }),
        );
        body = body.push(
            checkbox(self.start_muted).label("Start with my microphone muted").size(18).label_scale(Scale::Meta).on_toggle(Msg::StartMuted),
        );
        surface(body, Surface::Ringing)
            .width(540)
            .padding(iced::Padding { top: tokens::S8, right: tokens::S8, bottom: tokens::S6, left: tokens::S8 })
            .into()
    }

    fn share_dialog<'a>(&'a self, kit: &'a Kit, d: &'a share::Dialog) -> Element<'a, Msg> {
        let title = if d.live { "Stream settings" } else { "Screen Share" };
        let mut dialog = crate::ui::organisms::dialog(title).close(&kit.icons, Msg::CloseShare).wide();
        if d.choosing {
            let tabs = row![
                button_with(label("Applications", Scale::Body), ButtonKind::Tab { selected: d.tab == Tab::Windows }).padding([6.0, tokens::S3]).on_press(Msg::ShareTab(Tab::Windows)),
                button_with(label("Screens", Scale::Body), ButtonKind::Tab { selected: d.tab == Tab::Screens }).padding([6.0, tokens::S3]).on_press(Msg::ShareTab(Tab::Screens)),
            ]
            .spacing(tokens::S1);
            dialog = dialog.push(tabs);
            let shown = d.shown();
            match &d.sources {
                None => dialog = dialog.push(label("Looking for screens and windows\u{2026}", Scale::Body).tone(Tone::Muted)),
                Some(Err(e)) => dialog = dialog.push(label(e.as_str(), Scale::Body).tone(Tone::Muted)),
                Some(Ok(list)) if !list.is_empty() && shown.is_empty() => {
                    dialog = dialog.push(label(if d.tab == Tab::Windows { "No windows to share." } else { "No screens to share." }, Scale::Body).tone(Tone::Muted))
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
                    let thumb = surface(thumb, Surface::Media(tokens::R3)).width(Length::Fill);
                    button_with(column![thumb, label(share::Dialog::label(s), Scale::Sm)].spacing(tokens::S1), ButtonKind::Ghost).width(Length::Fill).padding(tokens::S1).on_press(Msg::SharePick(i)).into()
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
                Some(_) => btn("Back", Some(Msg::ShareChoose(false)), ButtonKind::Outline),
                None => btn("Cancel", Some(Msg::CloseShare), ButtonKind::Outline),
            });
            return dialog.into();
        }
        let what = row![
            kit.icons.view(Icon::Monitor, 16.0, kit.palette().text_strong),
            container(label(d.source.as_ref().map_or("Your screen", |s| s.name.as_str()), Scale::Body)).width(Length::Fill),
            button_with(label("Change", Scale::Sm), ButtonKind::Outline).padding([4.0, tokens::S3]).on_press(Msg::ShareChoose(true)),
        ]
        .spacing(tokens::S2)
        .align_y(Alignment::Center);
        let note = match (&d.sound_failed, d.sound_available) {
            (Some(e), _) => e.clone(),
            (None, Some(false)) => "Not available on this system. People hear your microphone only.".into(),
            _ => "What other apps play. The call\u{2019}s own voices are left out.".into(),
        };
        let mut sound = checkbox(d.sound).label("Share your computer\u{2019}s sound");
        if d.sound_available != Some(false) {
            sound = sound.on_toggle(Msg::ShareSound);
        }
        dialog = dialog.push(column![section_title("WHAT YOU\u{2019}RE STREAMING"), surface(what, Surface::Card).padding([tokens::S2, tokens::S3]), sound, label(note, Scale::Meta).tone(Tone::Muted)].spacing(tokens::S1));
        dialog = dialog.push(column![section_title("STREAMING TO"), surface(row![kit.icons.view(Icon::Volume2, 16.0, kit.palette().text_strong), label(self.call_name(), Scale::Body)].spacing(tokens::S2), Surface::Card).padding([tokens::S2, tokens::S3]).width(Length::Fill)].spacing(tokens::S1));
        let s = self.share_settings;
        let presets: Vec<String> = {
            let mut v: Vec<String> = share::PRESETS.iter().map(|p| p.0.to_owned()).collect();
            if s.preset() == "Custom" {
                v.push("Custom".into());
            }
            v
        };
        let segments = |title: &'static str, options: &'static [(u32, &'static str)], value: u32, on: fn(u32) -> Msg| -> Element<'a, Msg> {
            let buttons = row(options.iter().map(|(v, t)| {
                button_with(container(label(*t, Scale::Meta).weight(Weight::Semibold)).center_x(Length::Fill), if *v == value { ButtonKind::Primary } else { ButtonKind::Secondary })
                    .width(Length::Fill)
                    .padding([8.0, 4.0])
                    .on_press(on(*v))
                    .into()
            }));
            column![section_title(title), buttons].spacing(tokens::S1).width(Length::Fill).into()
        };
        let quality = column![
            select(presets, Some(s.preset().to_owned()), Msg::SharePreset),
            row![segments("RESOLUTION", &share::HEIGHTS, s.height, Msg::ShareHeight), segments("FRAME RATE", &share::RATES, s.fps, Msg::ShareFps)].spacing(tokens::S3),
            row![section_title("BITRATE"), Space::new().width(Length::Fill), label(s.bitrate_label(), Scale::Meta).tone(Tone::Muted)],
            slider(share::BITRATE_MIN..=share::BITRATE_MAX, s.kbps, Msg::ShareKbps).step(share::BITRATE_STEP),
            label("A slow connection lowers the frame rate first, so text stays sharp. Your computer may not reach 60 fps at high resolutions.", Scale::Meta).tone(Tone::Muted),
        ]
        .spacing(tokens::S3);
        dialog = dialog.push(column![section_title("STREAM QUALITY"), surface(quality, Surface::Card).padding(tokens::S3)].spacing(tokens::S1));
        if d.live {
            dialog = dialog.action(btn("Done", Some(Msg::CloseShare), ButtonKind::Primary));
        } else {
            dialog = dialog.action(btn("Back", Some(Msg::ShareChoose(true)), ButtonKind::Outline));
            dialog = dialog.action(btn("Go Live", d.source.is_some().then_some(Msg::GoLive), ButtonKind::Primary));
        }
        dialog.into()
    }

    // ----- The lobby -----

    fn lobby<'a>(&'a self, cx: &Cx<'a>, kit: &'a Kit) -> Pane<'a, Msg> {
        let Some(info) = self.live.as_ref().and_then(|(_, q)| q.value()) else { return Pane::whole(Space::new()) };
        let Some(live) = &info.live else { return Pane::whole(Space::new()) };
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
                let ring = surface(Avatar::new(r, n).custom_px(20.0, 7.0), Surface::Cutout).padding(2);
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
        let mut title = row![face, label(info.name.as_str(), Scale::Body).weight(Weight::Semibold).tone(Tone::Strong).wrapping(Wrapping::None)]
            .spacing(tokens::S2)
            .align_y(Alignment::Center);
        if info.group {
            title = title.push(label(format!("{} member{}", info.members, if info.members == 1 { "" } else { "s" }), Scale::Meta).tone(Tone::Muted));
            title = title.push(ok_pill(None, "Members only".into()));
        }
        let dot = atoms::dot(8.0, |p| p.success);
        let since = clock_label(live.started_ms);
        title = title.push(ok_pill(Some(dot), if since.is_empty() { "Call in progress".into() } else { format!("Call in progress \u{b7} {since}") }));
        let join = button_with(container(label("Join", Scale::Ui).weight(Weight::Semibold)).center_y(Length::Fill), ButtonKind::Success).height(32).padding([0.0, tokens::S4]).on_press(Msg::JoinLive);
        let header = header_bar(title.into(), Some(container(join).center_y(32).into()));

        let face: Element<'a, Msg> = match self.self_camera.as_ref().filter(|_| self.lobby_camera) {
            Some(h) => image(h.clone()).width(Length::Fill).height(Length::Fill).into(),
            None => {
                let (root, name) = self.me().unwrap_or(("", "?"));
                container(column![Avatar::new(root, name).size(AvatarSize::Xl), label(if self.lobby_camera { "Starting your camera" } else { "Your camera is off" }, Scale::Meta).tone(Tone::Muted)].spacing(tokens::S2).align_x(Alignment::Center))
                    .center(Length::Fill)
                    .into()
            }
        };
        let lit = meter_bars(self.level.map(|l| l.db), self.lobby_mic_on);
        let meter = row((0..METER_BARS).map(|i| {
            let on = i < lit;
            let color = if !on { p.elevated } else if i >= 12 { palette::METER_HOT } else { p.success };
            surface(Space::new(), Surface::Block(color, 1.0)).width(6).height(if on { 12 } else { 6 }).into()
        }))
        .spacing(2)
        .height(14)
        .align_y(Alignment::Center);
        // The preview's own small ghost buttons (`size="icon"`, 16 px glyphs), not the call's round controls.
        let small = |icon: Icon, label: &'static str, on: Option<Msg>| -> Element<'a, Msg> {
            let b = button_with(container(kit.icons.view(icon, tokens::ICON_SM, p.text)).center(Length::Fill), ButtonKind::Icon).width(tokens::HIT).height(tokens::HIT).padding(0).on_press_maybe(on);
            tip(b, label, TipPosition::Top)
        };
        let mic = small(if self.lobby_mic_on { Icon::Mic } else { Icon::MicOff }, if self.lobby_mic_on { "Mute" } else { "Unmute" }, Some(Msg::LobbyMic));
        let cam_on = !self.tor() || self.lobby_camera;
        let cam = small(
            if self.lobby_camera { Icon::Video } else { Icon::VideoOff },
            if !cam_on { TOR_NO_VIDEO } else if self.lobby_camera { "Turn Off Camera" } else { "Turn On Camera" },
            cam_on.then_some(Msg::LobbyCamera),
        );
        let note_badge = atoms::badge(label("Only you can see this preview", Scale::Meta).weight(Weight::Semibold).line_height(lh(16.0)), Badge::Caption);
        let preview = stack![
            surface(face, Surface::Preview).width(Length::Fill).height(300),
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
                    let select = select_rail(options, Some(chosen.clone().unwrap_or_else(|| SYSTEM_DEFAULT.to_owned())), on);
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
            headline("Join the call?"),
            label(subtitle, Scale::Ui).tone(Tone::Muted).line_height(lh(21.0)),
            row![container(preview).width(Length::FillPortion(13)), container(devices).width(Length::FillPortion(10))].spacing(tokens::S4),
            surface(row![kit.icons.view(Icon::ShieldCheck, 16.0, p.success_text), label(note, Scale::Ui).tone(Tone::Muted)].spacing(tokens::S2), Surface::Panel)
                .padding([12.0, tokens::S4])
                .width(Length::Fill),
        ]
        .spacing(tokens::S4)
        .max_width(760.0 - 2.0 * tokens::S6);
        if self.tor() {
            body = body.push(label(TOR_CALL_NOTE, Scale::Ui).tone(Tone::Warn));
        }
        body = body.push(
            row![
                button_with(container(label("Not now", Scale::Ui)).center_y(Length::Fill), ButtonKind::Ghost).height(40).padding([0.0, tokens::S4]).on_press(Msg::LobbyDismiss),
                Space::new().width(Length::Fill),
                label(format!("{} \u{b7} {}", if self.lobby_mic_on { "Mic on" } else { "Mic off" }, if self.lobby_camera { "camera on" } else { "camera off" }), Scale::Meta).tone(Tone::Muted),
                button_with(container(label("Join call", Scale::Ui).weight(Weight::Semibold)).center(Length::Fill), ButtonKind::Success).width(120).height(40).padding([0.0, tokens::S4]).on_press(Msg::JoinLive),
            ]
            .spacing(tokens::S3)
            .align_y(Alignment::Center),
        );
        let page = scrollable(container(body).padding([tokens::S8, tokens::S6]).center_x(Length::Fill)).height(Length::Fill);
        Pane::headed(header, page)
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
        Some(crate::ui::organisms::right_column(card, tokens::RIGHT_W))
    }

    fn lobby_roster<'a>(&'a self, kit: &'a Kit) -> Option<Element<'a, Msg>> {
        let _ = kit;
        let live = self.live.as_ref().and_then(|(_, q)| q.value())?.live.as_ref()?;
        let heading = |t: String| label(t, Scale::Meta).weight(Weight::Semibold).tone(Tone::Muted);
        let person = |root: &'a str, name: &'a str, detail: Option<&'static str>| -> Element<'a, Msg> {
            let mut words = column![label(name, Scale::Ui).weight(Weight::Semibold).tone(Tone::Strong)];
            if let Some(d) = detail {
                words = words.push(label(d, Scale::Meta).tone(Tone::Muted));
            }
            row![Avatar::new(root, name).size(AvatarSize::Sm), words].spacing(tokens::S3).align_y(Alignment::Center).into()
        };
        let mut col = column![row![
            heading(format!("IN THE CALL \u{2014} {}", live.participants.len())),
            Space::new().width(Length::Fill),
            label(clock_label(live.started_ms), Scale::Meta).weight(Weight::Mono).tone(Tone::Muted),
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
        let section = |title: &'static str, body: String| -> Element<'a, Msg> {
            column![
                container(column![
                    label(title.to_uppercase(), Scale::Meta).weight(Weight::Semibold).tone(Tone::Muted),
                    label(body, Scale::Sm).line_height(lh(19.0)),
                ].spacing(tokens::S1))
                .padding([tokens::S3, tokens::S4]),
                separator(),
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
        let title = container(label("Call details", Scale::Sm).weight(Weight::Semibold).tone(Tone::Strong)).padding([0.0, tokens::S4]).height(48).center_y(48);
        column![title, separator(), scrollable(container(col).padding(iced::Padding { top: 0.0, right: tokens::S2, bottom: tokens::S2, left: tokens::S2 })).height(Length::Fill)].into()
    }

    // ----- Elsewhere in the shell -----

    /// The call bar for the bottom of the sidebar, while this device is in a call or joining one: where the call is
    /// (pressing it goes there), how long it has run, push-to-talk, and mute, deafen and leave.
    pub fn mini_bar<'a>(&'a self, kit: &'a Kit) -> Option<Element<'a, Msg>> {
        // The user panel's voice strip (`VoiceStrip` in `user-bar.tsx`): 60 px, the state and where, and Disconnect.
        let p = kit.palette();
        let call = self.call();
        if call.is_none() && self.joining.is_none() {
            return self.ended_recently().map(|e| ended_bar(kit, e));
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
            label(status, Scale::Sm).weight(Weight::Semibold).tone(Tone::Color(color)),
            label(place, Scale::Meta).tone(Tone::Muted).wrapping(Wrapping::None),
        ];
        let mut name = button_with(words, ButtonKind::Bare).padding(0).width(Length::Fill);
        if let Some(route) = target {
            name = name.on_press(Msg::Out(super::Out::Navigate(route)));
        }
        let mut r = row![name].spacing(tokens::S2).align_y(Alignment::Center);
        if let Some(key) = self.env.as_ref().and_then(|e| e.ptt_key.as_deref()).filter(|_| call.is_some()) {
            r = r.push(tip(atoms::pill(key, if self.ptt_held { Pill::Success } else { Pill::Neutral }), "Push to talk", TipPosition::Top));
        }
        if call.is_some() {
            let leave = button_with(container(kit.icons.view(Icon::PhoneOff, tokens::ICON, p.danger_text)).center(Length::Fill), ButtonKind::Icon)
                .width(tokens::HIT)
                .height(tokens::HIT)
                .padding(0)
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
            let head = button_with(row![kit.icons.view(Icon::Volume2, 18.0, p.muted), label(ch.name.as_str(), Scale::Body)].spacing(tokens::S2).align_y(Alignment::Center), ButtonKind::Row { selected: connected })
                .width(Length::Fill)
                .padding([6.0, tokens::S2])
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
        let mut r = row![Avatar::new(root, name).size(AvatarSize::Sm).speaking(speaking), container(label(name, Scale::Sm).tone(Tone::Color(if faded { p.faint } else { p.text }))).width(Length::Fill)]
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
            || container(label("This stream can\u{2019}t be shown here. Close this window to watch it in the call.", Scale::Body).tone(Tone::Color(ON_MEDIA))).center(Length::Fill).into(),
            |t| t.fit(Fit::Contain).view(),
        );
        let picture = sensor(container(picture).width(Length::Fill).height(Length::Fill)).on_show(Msg::PopoutSize).on_resize(Msg::PopoutSize);
        let tools = row![
            stage_button(kit, if popout.on_top { Icon::PinOff } else { Icon::Pin }, if popout.on_top { "Stop staying on top" } else { "Stay on top" }, Msg::PopoutOnTop),
            stage_button(kit, if popout.fullscreen { Icon::Minimize } else { Icon::Maximize }, if popout.fullscreen { "Exit full screen" } else { "Full screen" }, Msg::PopoutFullscreen),
        ]
        .spacing(6);
        let layers = stack![
            surface(picture, Surface::Media(0.0)).width(Length::Fill).height(Length::Fill),
            container(badge(row![kit.icons.view(Icon::Monitor, 14.0, ON_MEDIA), label(popout.name.as_str(), Scale::Caption)].spacing(6))).align_bottom(Length::Fill).align_left(Length::Fill).padding(10),
            container(tools).align_top(Length::Fill).align_right(Length::Fill).padding(10),
        ];
        mouse_area(layers).on_double_click(Msg::PopoutFullscreen).into()
    }

    /// The pop-out window's title.
    pub fn stream_window_title(&self) -> String {
        self.popout.as_ref().map_or_else(|| "Stream".into(), |p| format!("{}\u{2019}s screen", p.name))
    }
}

/// The ended call's Rejoin or Call back, primary, with its glyph.
fn again_button<'a>(kit: &'a Kit, e: &Ended) -> Element<'a, Msg> {
    btn_icon(&kit.icons, Icon::Phone, call_end::again_label(e.kind, e.reason), Some(Msg::Again), ButtonKind::Primary).into()
}

/// "Lasted 12:04 · With Ana and Ben", whichever of the two there is.
fn ended_meta(e: &Ended) -> String {
    let names: Vec<&str> = e.people.iter().map(|(_, n)| n.as_str()).collect();
    // A direct call's person is in the title and the reason already.
    let with = if e.kind == CallKind::Direct { None } else { call_end::with_line(&names) };
    [call_end::lasted(e.reason, e.lasted_ms), with].into_iter().flatten().collect::<Vec<_>>().join(" \u{b7} ")
}

/// A voice channel's ended call (`Board::Ended`): a quiet mark, why it ended, how long and with whom, and Rejoin.
fn ended_card<'a>(kit: &'a Kit, e: &'a Ended) -> Element<'a, Msg> {
    let problem = call_end::is_problem(e.reason);
    let mark_color = if problem { kit.palette().warn } else { kit.palette().muted };
    let mark = surface(container(kit.icons.view(Icon::PhoneOff, 28.0, mark_color)).center(64), Surface::Patch(|p| p.elevated, 32.0)).width(64).height(64);
    let mut faces = row![].spacing(2).align_y(Alignment::Center);
    for (root, name) in e.people.iter().take(5) {
        faces = faces.push(Avatar::new(root, name).size(AvatarSize::Sm));
    }
    let meta = ended_meta(e);
    let mut col = column![
        mark,
        label(call_end::title(e.reason), Scale::Head).weight(Weight::Bold).tone(Tone::Strong),
        label(call_end::reason_text(e.reason, e.kind, &e.name, ALONE_AFTER_MS / 1000), Scale::Body).tone(if problem { Tone::Warn } else { Tone::Muted }).align_x(Alignment::Center),
    ]
    .spacing(tokens::S2)
    .align_x(Alignment::Center)
    .max_width(560);
    if !meta.is_empty() || !e.people.is_empty() {
        col = col.push(row![faces, label(meta, Scale::Sm).tone(Tone::Muted)].spacing(tokens::S2).align_y(Alignment::Center));
    }
    col = col.push(
        container(row![again_button(kit, e), btn("Dismiss", Some(Msg::DismissEnded), ButtonKind::Secondary)].spacing(tokens::S3).align_y(Alignment::Center))
            .padding(iced::Padding { top: tokens::S3, ..Default::default() }),
    );
    col.into()
}

/// A direct or group call's end, as a strip over the conversation: why, how long, Call back or Rejoin, Dismiss.
fn ended_strip<'a>(kit: &'a Kit, e: &'a Ended) -> Element<'a, Msg> {
    let tone = if call_end::is_problem(e.reason) { NoticeTone::Warn } else { NoticeTone::Quiet };
    let meta = ended_meta(e);
    let reason = call_end::reason_text(e.reason, e.kind, &e.name, ALONE_AFTER_MS / 1000);
    let detail = if meta.is_empty() { reason } else { format!("{reason} \u{b7} {meta}") };
    let dismiss = tip(atoms::IconButton::new(&kit.icons, Icon::X, ButtonKind::Icon).size(28.0).on_press(Msg::DismissEnded), "Dismiss", TipPosition::Top);
    notice_strip(&kit.icons, Icon::PhoneOff, tone, call_end::title(e.reason), Some(&detail), vec![btn_sm(call_end::again_label(e.kind, e.reason), Some(Msg::Again), ButtonKind::Primary).into(), dismiss])
}

/// The call bar for a few seconds after a call ends, so it does not vanish under the pointer: what ended, how long it
/// lasted, and Rejoin.
fn ended_bar<'a>(kit: &'a Kit, e: &'a Ended) -> Element<'a, Msg> {
    let p = kit.palette();
    let color = if call_end::is_problem(e.reason) { p.warn } else { p.muted };
    let place = [Some(e.name.clone()), call_end::lasted(e.reason, e.lasted_ms)].into_iter().flatten().collect::<Vec<_>>().join(" \u{b7} ");
    let words = column![
        label(call_end::title(e.reason), Scale::Sm).weight(Weight::Semibold).tone(Tone::Color(color)),
        label(place, Scale::Meta).tone(Tone::Muted).wrapping(Wrapping::None),
    ];
    let name = button_with(words, ButtonKind::Bare).padding(0).width(Length::Fill).on_press(Msg::Out(super::Out::Navigate(e.place.route())));
    let again = button_with(container(kit.icons.view(Icon::Phone, tokens::ICON, p.success_text)).center(Length::Fill), ButtonKind::Icon).width(tokens::HIT).height(tokens::HIT).padding(0).on_press(Msg::Again);
    let r = row![name, tip(again, call_end::again_label(e.kind, e.reason), TipPosition::Top)].spacing(tokens::S2).align_y(Alignment::Center);
    container(r).padding(iced::Padding { top: 0.0, right: tokens::S2, bottom: 0.0, left: tokens::S4 }).height(60).center_y(60).width(Length::Fill).into()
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
