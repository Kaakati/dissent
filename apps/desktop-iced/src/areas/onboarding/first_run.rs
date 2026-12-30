//! The first-run identity screen (`onboarding.tsx`), shown once while the engine reports `me.first_run`: the display
//! name and picture, the recovery phrase to write down, and two ways to bring an identity instead: restore from a
//! phrase, or link this install as a new device of one. The engine clears the flag on Continue; restoring or linking
//! replaces the engine ([`Out::EngineRestarted`]).

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use dissent_app::Services;
use dissent_core::{Engine, EngineEvent, MeView};
use iced::widget::{button, checkbox, column, container, row, text, text_editor, text_input, Space};
use iced::{Alignment, Element, Length, Task};

use super::{brand, callout};
use crate::areas::files::os::{Pick, PickFn};
use crate::areas::Cx;
use crate::boot::Booted;
use crate::ui::avatar::{Avatar, AvatarSize};
use crate::ui::icons::Icon;
use crate::ui::style::button::Button as B;
use crate::ui::{fonts, modal, style, tokens, Palette};

/// How long a copied phrase stays on the clipboard.
pub const CLEAR_AFTER: Duration = Duration::from_secs(60);
pub const COPIED: &str = "Recovery phrase copied. The clipboard is cleared in 60 seconds.";
/// The display name's input.
pub const NAME_ID: &str = "first-run-name";

#[derive(Clone, Debug)]
pub enum Out {
    /// The identity was restored or linked: the engine was replaced. Swap it in as after a boot.
    EngineRestarted(Booted),
    /// Continue and recover with guardians: open the recovery flows.
    RecoverWithGuardians,
    Toast(String),
}

#[derive(Clone, Debug)]
pub enum Msg {
    /// Read `me` and open the screen when it is a first run (send once the engine runs).
    Check,
    Me(Result<Arc<MeView>, String>),
    Words(Result<Vec<String>, String>),
    Name(String),
    ChoosePicture,
    PicturePicked(Option<Vec<PathBuf>>),
    PictureSet(Result<(), String>),
    Saved(bool),
    Copy,
    Continue { guardians: bool },
    Finished(Result<bool, String>),
    OpenRestore,
    RestoreEdit(text_editor::Action),
    Restore,
    OpenLink,
    LinkCode(Result<String, String>),
    Grant(String),
    FinishLink,
    Restarted(Result<Booted, String>),
    CloseDialog,
    Out(Out),
}

#[derive(Debug, Default)]
enum Dialog {
    #[default]
    None,
    Restore { phrase: text_editor::Content, busy: bool, error: Option<String> },
    Link { code: Option<Result<String, String>>, grant: String, busy: bool, error: Option<String> },
}

pub struct State {
    open: bool,
    me: Option<Arc<MeView>>,
    words: Option<Result<Vec<String>, String>>,
    name: String,
    saved: bool,
    busy: bool,
    picture_busy: bool,
    dialog: Dialog,
    error: Option<String>,
    /// Whether the guardians feature is on (`has('guardians')`): shows "Continue and recover with guardians".
    pub guardians: bool,
    picker: PickFn,
    icons: crate::ui::icons::Icons,
}

impl std::fmt::Debug for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never the phrase.
        f.debug_struct("first_run::State").field("open", &self.open).finish_non_exhaustive()
    }
}

impl Default for State {
    fn default() -> Self {
        Self::with_picker(crate::areas::files::os::system_pick)
    }
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tokio::task::spawn_blocking(f).await.map_err(|e| e.to_string())
}

/// A chosen picture as the engine takes an avatar: centred square, 256 px or smaller, PNG under 256 KB.
pub fn avatar_bytes(source: &[u8]) -> Result<Vec<u8>, String> {
    use dissent_ui_model::crop::{centred, sizes, AVATAR_MAX_BYTES, AVATAR_SIDE};
    let img = image::load_from_memory(source).map_err(|_| "That file is not a picture Dissent can read.".to_string())?;
    let r = centred(img.width(), img.height(), 1, 1);
    let square = img.crop_imm(r.x, r.y, r.w, r.h);
    let side = AVATAR_SIDE.min(r.w.max(1));
    for (w, _) in sizes(side, side) {
        let scaled = square.resize_exact(w.max(1), w.max(1), image::imageops::FilterType::Lanczos3);
        let mut out = Vec::new();
        scaled.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).map_err(|e| e.to_string())?;
        if out.len() <= AVATAR_MAX_BYTES {
            return Ok(out);
        }
    }
    Err("That picture is too large to use.".into())
}

/// The services, or why this cannot replace the identity (tests start engines without them).
fn need(services: Option<Arc<Services>>) -> Result<Arc<Services>, String> {
    services.ok_or_else(|| "This build has no profile services.".to_string())
}

fn booted(services: Arc<Services>, engine: dissent_app::Result<Engine>) -> Result<Booted, String> {
    let engine = engine.map_err(|e| e.to_string())?;
    Ok(Booted { engine, generation: services.generation(), services: Some(services) })
}

impl State {
    pub fn with_picker(picker: PickFn) -> Self {
        Self {
            open: false,
            me: None,
            words: None,
            name: String::new(),
            saved: false,
            busy: false,
            picture_busy: false,
            dialog: Dialog::None,
            error: None,
            guardians: false,
            picker,
            icons: crate::ui::icons::Icons::new(),
        }
    }

    /// Whether the screen shows: it covers the app until Continue.
    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn words(&self) -> Option<&[String]> {
        self.words.as_ref().and_then(|w| w.as_ref().ok()).map(Vec::as_slice)
    }

    pub fn me(&self) -> Option<&MeView> {
        self.me.as_deref()
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// The open dialog's error.
    pub fn dialog_error(&self) -> Option<&str> {
        match &self.dialog {
            Dialog::Restore { error, .. } | Dialog::Link { error, .. } => error.as_deref(),
            Dialog::None => None,
        }
    }

    pub fn link_code(&self) -> Option<&str> {
        match &self.dialog {
            Dialog::Link { code: Some(Ok(c)), .. } => Some(c),
            _ => None,
        }
    }

    /// Name and picture changes while the screen is open re-read `me`.
    pub fn on_event(&mut self, event: &EngineEvent) -> bool {
        self.open && matches!(event, EngineEvent::AvatarChanged { root_id: Some(_), .. })
    }

    pub fn flush(&mut self, cx: &Cx) -> Task<Msg> {
        self.read_me(cx.engine)
    }

    fn read_me(&self, engine: &Engine) -> Task<Msg> {
        let engine = engine.clone();
        Task::perform(blocking(move || Arc::new(engine.me())), Msg::Me)
    }

    pub fn update(&mut self, msg: Msg, cx: &Cx) -> Task<Msg> {
        let engine = cx.engine.clone();
        let services = cx.services.cloned();
        match msg {
            Msg::Check => self.read_me(cx.engine),
            Msg::Me(Ok(me)) => {
                let opening = me.first_run && !self.open;
                if self.name.is_empty() || opening {
                    self.name = me.display_name.clone();
                }
                self.me = Some(me.clone());
                if !opening {
                    return Task::none();
                }
                // Each showing starts unticked and reads the phrase afresh.
                self.open = true;
                self.saved = false;
                self.words = None;
                let Some(services) = services else {
                    let e = "This build has no profile services.".to_string();
                    self.error = Some(e.clone());
                    self.words = Some(Err(e));
                    return Task::none();
                };
                Task::perform(
                    blocking(move || {
                        dissent_app::identity::export_phrase(&services).map(|p| p.split_whitespace().map(String::from).collect()).map_err(|e| e.to_string())
                    }),
                    |r| Msg::Words(r.and_then(|w| w)),
                )
            }
            Msg::Me(Err(e)) => {
                self.error = Some(e);
                Task::none()
            }
            Msg::Words(r) => {
                if let Err(e) = &r {
                    self.error = Some(e.clone());
                }
                self.words = Some(r);
                Task::none()
            }
            Msg::Name(n) => {
                self.name = n;
                Task::none()
            }
            Msg::ChoosePicture => {
                if self.picture_busy {
                    return Task::none();
                }
                Task::perform((self.picker)(Pick::Image { title: "Choose a picture".into() }), Msg::PicturePicked)
            }
            Msg::PicturePicked(Some(paths)) => {
                let Some(path) = paths.into_iter().next() else { return Task::none() };
                self.picture_busy = true;
                Task::perform(
                    async move {
                        let bytes = blocking(move || std::fs::read(&path).map_err(|e| e.to_string()).and_then(|b| avatar_bytes(&b))).await??;
                        engine.set_avatar(bytes).await.map_err(|e| e.to_string())
                    },
                    Msg::PictureSet,
                )
            }
            Msg::PicturePicked(None) => Task::none(),
            Msg::PictureSet(r) => {
                self.picture_busy = false;
                match r {
                    Ok(()) => self.read_me(cx.engine),
                    Err(e) => Task::done(Msg::Out(Out::Toast(e))),
                }
            }
            Msg::Saved(on) => {
                self.saved = on;
                Task::none()
            }
            Msg::Copy => {
                let Some(words) = self.words() else { return Task::none() };
                let phrase = words.join(" ");
                let Some(services) = services else { return Task::none() };
                // The secret clipboard clears itself after a minute, and only if it still holds the phrase.
                Task::perform(blocking(move || services.clipboard().copy_secret_for(phrase, CLEAR_AFTER).map(drop).map_err(|e| e.to_string())), |r| {
                    Msg::Out(Out::Toast(match r.and_then(|r| r) {
                        Ok(()) => COPIED.into(),
                        Err(e) => e,
                    }))
                })
            }
            Msg::Continue { guardians } => {
                if !self.saved || self.busy {
                    return Task::none();
                }
                self.busy = true;
                self.error = None;
                let name = self.name.trim().to_string();
                let rename = self.me.as_ref().is_some_and(|m| !name.is_empty() && m.display_name != name);
                Task::perform(
                    async move {
                        if rename {
                            engine.set_display_name(name).await.map_err(|e| e.to_string())?;
                        }
                        let done = engine.clone();
                        blocking(move || done.complete_first_run().map_err(|e| e.to_string())).await??;
                        Ok(guardians)
                    },
                    Msg::Finished,
                )
            }
            Msg::Finished(r) => {
                self.busy = false;
                match r {
                    Ok(guardians) => {
                        self.close();
                        if guardians {
                            return Task::done(Msg::Out(Out::RecoverWithGuardians));
                        }
                        Task::none()
                    }
                    Err(e) => {
                        self.error = Some(e);
                        Task::none()
                    }
                }
            }
            Msg::OpenRestore => {
                self.dialog = Dialog::Restore { phrase: text_editor::Content::new(), busy: false, error: None };
                Task::none()
            }
            Msg::RestoreEdit(action) => {
                if let Dialog::Restore { phrase, .. } = &mut self.dialog {
                    phrase.perform(action);
                }
                Task::none()
            }
            Msg::Restore => {
                let Dialog::Restore { phrase, busy, error } = &mut self.dialog else { return Task::none() };
                let words = phrase.text().split_whitespace().collect::<Vec<_>>().join(" ");
                if words.is_empty() || *busy {
                    return Task::none();
                }
                *busy = true;
                *error = None;
                Task::perform(
                    async move {
                        let s = need(services)?;
                        let engine = dissent_app::identity::import_phrase(&s, &words).await;
                        booted(s, engine)
                    },
                    Msg::Restarted,
                )
            }
            Msg::OpenLink => {
                self.dialog = Dialog::Link { code: None, grant: String::new(), busy: false, error: None };
                let Some(services) = services else {
                    self.dialog = Dialog::Link { code: Some(Err("This build has no profile services.".into())), grant: String::new(), busy: false, error: None };
                    return Task::none();
                };
                Task::perform(blocking(move || dissent_app::identity::link_device_code(&services).map_err(|e| e.to_string())), |r| Msg::LinkCode(r.and_then(|c| c)))
            }
            Msg::LinkCode(r) => {
                if let Dialog::Link { code, .. } = &mut self.dialog {
                    *code = Some(r);
                }
                Task::none()
            }
            Msg::Grant(g) => {
                if let Dialog::Link { grant, .. } = &mut self.dialog {
                    *grant = g;
                }
                Task::none()
            }
            Msg::FinishLink => {
                let Dialog::Link { grant, busy, error, code: Some(Ok(_)) } = &mut self.dialog else { return Task::none() };
                let grant = grant.trim().to_string();
                if grant.is_empty() || *busy {
                    return Task::none();
                }
                *busy = true;
                *error = None;
                Task::perform(
                    async move {
                        let s = need(services)?;
                        let engine = dissent_app::identity::finish_device_link(&s, &grant).await;
                        booted(s, engine)
                    },
                    Msg::Restarted,
                )
            }
            Msg::Restarted(Ok(booted)) => {
                self.close();
                Task::batch([Task::done(Msg::Out(Out::Toast("Identity restored".into()))), Task::done(Msg::Out(Out::EngineRestarted(booted)))])
            }
            Msg::Restarted(Err(e)) => {
                match &mut self.dialog {
                    Dialog::Restore { busy, error, .. } | Dialog::Link { busy, error, .. } => {
                        *busy = false;
                        *error = Some(e);
                    }
                    Dialog::None => self.error = Some(e),
                }
                Task::none()
            }
            Msg::CloseDialog => {
                let busy = matches!(self.dialog, Dialog::Restore { busy: true, .. } | Dialog::Link { busy: true, .. });
                if !busy {
                    self.dialog = Dialog::None;
                }
                Task::none()
            }
            Msg::Out(_) => Task::none(),
        }
    }

    fn close(&mut self) {
        self.open = false;
        self.dialog = Dialog::None;
        // The phrase leaves memory with the screen.
        self.words = None;
        self.saved = false;
    }

    /// Shows the screen with `words` as the phrase, for screenshots (never a real phrase).
    #[cfg(test)]
    pub fn show_for_test(&mut self, words: Vec<String>) {
        self.open = true;
        self.words = Some(Ok(words));
        self.error = None;
    }

    pub fn view<'a>(&'a self, _cx: &Cx<'a>) -> Element<'a, Msg> {
        if !self.open {
            return Space::new().into();
        }
        let icons = &self.icons;
        // The story (`px-[72px] py-20 gap-s-6`): the brand, the headline 40 px further down (`mt-s-10`), the lead, and
        // the steps at the bottom (`mt-auto`, 6 px apart).
        let left = column![
            brand(),
            Space::new().height(tokens::S4),
            text("You are your key, not an account.").size(51).line_height(lh(60.0)).font(fonts::BOLD).style(style::text::strong),
            container(
                text("No sign-up, email or phone number. Your identity was just created on this device, and no company keeps a list of users.")
                    .size(17)
                    .line_height(lh(28.0))
                    .style(style::text::muted)
            )
            .max_width(440),
            Space::new().height(Length::Fill),
            column![
                step("1", "Pick a display name", Step::Done),
                step("2", "Save your recovery phrase", Step::Current),
                step("3", "Join a server or add a contact", Step::Todo),
            ]
            .spacing(6),
        ]
        .spacing(tokens::S6)
        .padding([80.0, 72.0])
        .height(Length::Fill);

        let me = self.me.as_deref();
        let seed = me.map_or("", |m| m.root_id.as_str());
        let tag = me
            .and_then(|m| m.root_id.parse::<dissent_core::RootId>().ok())
            .map(|r| format!("·{}", dissent_ui_model::people::short_address(&r.address())))
            .unwrap_or_default();
        let shown = if self.name.trim().is_empty() { "?" } else { self.name.trim() };
        // The React card is one row: avatar, name and tag, help text (`bg-panel px-s-5 py-s-4 gap-s-4`). Here the name
        // is an input that looks like the name line, and the avatar is the button that picks a picture.
        let name = column![
            text_input("Set a display name later", &self.name)
                .id(iced::widget::Id::new(NAME_ID))
                .on_input(Msg::Name)
                .size(17)
                .line_height(lh(24.0))
                .font(fonts::SEMIBOLD)
                .padding([0.0, 0.0])
                .width(Length::Fill)
                .style(bare_input),
            text(tag).size(tokens::FS_UI).line_height(lh(20.0)).font(fonts::MONO).style(style::text::muted),
        ]
        .width(Length::Fill);
        let avatar = crate::ui::popover::tip(
            button(Avatar::new(seed, shown).size(AvatarSize::Md)).on_press_maybe((!self.picture_busy).then_some(Msg::ChoosePicture)).padding(0).style(style::button::ghost),
            if self.picture_busy { "Saving…" } else { "Choose picture" },
            crate::ui::popover::TipPosition::Top,
        );
        let profile = container(
            row![
                avatar,
                name,
                container(
                    text("Names can repeat. The tag after the dot comes from your key, so people can tell you apart.").size(tokens::FS_UI).line_height(lh(20.0)).style(style::text::muted)
                )
                .max_width(380),
            ]
            .spacing(tokens::S4)
            .align_y(Alignment::Center),
        )
        .padding([tokens::S4, tokens::S5])
        .width(Length::Fill)
        .style(style::container::card);

        // The phrase (`grid-cols-4 gap-2.5 rounded-lg bg-ink p-s-4`): 52 px cells on the sidebar surface, the number
        // right-aligned in 22 px, faint.
        let words = self.words().unwrap_or(&[]);
        let mut grid = column![].spacing(10);
        for (r, chunk) in words.chunks(4).enumerate() {
            grid = grid.push(
                row(chunk.iter().enumerate().map(|(i, w)| {
                    container(
                        row![
                            text(format!("{}", r * 4 + i + 1)).size(tokens::FS_CAPTION).font(fonts::MONO).style(style::text::faint).width(22).align_x(iced::alignment::Horizontal::Right),
                            text(w).size(tokens::FS_BODY).font(fonts::MONO).style(style::text::strong),
                        ]
                        .spacing(tokens::S3)
                        .align_y(Alignment::Center),
                    )
                    .padding([0.0, tokens::S4])
                    .height(52)
                    .center_y(52)
                    .width(Length::Fill)
                    .style(|t: &iced::Theme| surface(Palette::of(t).sidebar))
                    .into()
                }))
                .spacing(10),
            );
        }
        let grid = container(grid).padding(tokens::S4).width(Length::Fill).style(|t: &iced::Theme| surface(Palette::of(t).ink));

        // The actions (`gap-s-3`): the box and its label take the room left, then 44 px buttons.
        let tall = |b: button::Button<'a, Msg>| b.padding([13.0, tokens::S5]);
        let mut actions = row![
            checkbox(self.saved)
                .label("I wrote these words down somewhere safe")
                .on_toggle(Msg::Saved)
                .size(20)
                .spacing(tokens::S3)
                .text_size(tokens::FS_UI)
                .text_line_height(lh(20.0))
                .style(style::checkbox::field)
                .width(Length::Fill),
            tall(modal::btn_icon(icons, Icon::Copy, "Copy", (!words.is_empty()).then_some(Msg::Copy), B::Outline)),
        ]
        .spacing(tokens::S3)
        .align_y(Alignment::Center);
        let ready = self.saved && !self.busy;
        if self.guardians {
            actions = actions.push(tall(modal::btn("Continue and recover with guardians", ready.then_some(Msg::Continue { guardians: true }), B::Outline)));
        }
        actions = actions.push(modal::btn("Continue", ready.then_some(Msg::Continue { guardians: false }), B::Primary).padding([13.0, tokens::S6]));

        let mut right = column![
            text("Your recovery phrase").size(29).line_height(lh(38.0)).font(fonts::BOLD).style(style::text::strong),
            text(format!("With these {} words you can restore yourself on a new computer. Nobody else holds a copy, so nobody can recover it for you.", words.len()))
                .size(tokens::FS_BODY)
                .line_height(lh(22.0))
                .style(style::text::muted),
            grid,
            callout(icons, true, "Anyone with these words controls your identity. Keep them offline and never share them."),
            actions,
        ]
        .spacing(tokens::S6);
        if let Some(e) = &self.error {
            right = right.push(text(e).size(tokens::FS_UI).style(style::text::danger));
        }
        let body = |t: &'a str| text(t).size(tokens::FS_BODY).line_height(lh(22.0));
        // `text-accent-text hover:underline`.
        let link = |t: &'a str, m: Msg| {
            button(body(t)).on_press(m).padding(0).style(|t: &iced::Theme, _| button::Style { text_color: Palette::of(t).accent_text, ..Default::default() })
        };
        right = right.push(
            row![
                body("Already have an identity?").style(style::text::muted),
                link("Restore from a recovery phrase", Msg::OpenRestore),
                body("or").style(style::text::muted),
                link("link this computer to it", Msg::OpenLink),
            ]
            .spacing(tokens::S1)
            .wrap(),
        );
        // The right side (`items-center gap-s-6 py-[60px] bg-chat`): the profile card and the phrase column, each at most
        // 960 px wide, centred.
        let right = column![profile, right].spacing(tokens::S6).max_width(960.0);
        let right = container(iced::widget::scrollable(container(right).center_x(Length::Fill).padding([60.0, 0.0])).direction(style::scroll::thin()).style(style::scroll::default))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(|t: &iced::Theme| panel(t, |p| p.chat));
        // `grid-cols-[640px_minmax(0,1fr)] gap-s-2 bg-rail p-s-2`.
        let left = container(left).width(640).height(Length::Fill).style(|t: &iced::Theme| panel(t, |p| p.sidebar));
        let page = container(row![left, right].spacing(tokens::S2)).padding(tokens::S2).width(Length::Fill).height(Length::Fill).style(|t: &iced::Theme| surface_flat(Palette::of(t).rail));

        let layers = match &self.dialog {
            Dialog::None => Vec::new(),
            Dialog::Restore { phrase, busy, error } => {
                // `RestoreForm`: a three-row textarea, then its own footer band with Cancel (outline) and Restore.
                let mut d = modal::dialog("Restore from a recovery phrase")
                    .description("Replaces the identity on this device with the one from the phrase.")
                    .close(icons, Msg::CloseDialog)
                    .push(
                        text_editor(phrase)
                            .placeholder("24 recovery words, separated by spaces")
                            .on_action(Msg::RestoreEdit)
                            .size(tokens::FS_UI)
                            .line_height(lh(20.0))
                            .padding([tokens::S2, tokens::S3])
                            .height(78)
                            .style(style::input::editor),
                    );
                if let Some(e) = error {
                    d = d.push(text(e).size(tokens::FS_SM).style(style::text::danger));
                }
                let d = d.action(modal::btn("Cancel", Some(Msg::CloseDialog), B::Outline)).action(modal::btn("Restore", (!busy).then_some(Msg::Restore), B::Primary));
                vec![modal::Layer::new(d, (!busy).then_some(Msg::CloseDialog))]
            }
            Dialog::Link { code, grant, busy, error } => {
                let mut d = modal::dialog("Link to an existing identity")
                    .description("Makes this computer a new device of an identity you already have. Its current, new identity is replaced.")
                    .close(icons, Msg::CloseDialog)
                    .push(text("On a device that has your identity, open Settings, then Devices. Under \"Approve a new device\", paste this code and press Approve. It gives you a grant.").size(tokens::FS_UI).line_height(lh(20.0)));
                d = match code {
                    None => d.push(text("Making a link code…").size(tokens::FS_SM).style(style::text::muted)),
                    Some(Err(e)) => d.push(text(e).size(tokens::FS_SM).style(style::text::danger)),
                    Some(Ok(c)) => d.push(modal::input::<Msg>("", c).font(fonts::MONO).size(tokens::FS_META)),
                };
                d = d.push(modal::input("Paste the grant here", grant).on_input(Msg::Grant).on_submit(Msg::FinishLink));
                if let Some(e) = error {
                    d = d.push(text(e).size(tokens::FS_SM).style(style::text::danger));
                }
                let ready = !busy && matches!(code, Some(Ok(_))) && !grant.trim().is_empty();
                let d = d.action(modal::btn("Cancel", Some(Msg::CloseDialog), B::Outline)).action(modal::btn("Finish linking", ready.then_some(Msg::FinishLink), B::Primary));
                vec![modal::Layer::new(d, (!busy).then_some(Msg::CloseDialog))]
            }
        };
        modal::host(page, layers)
    }
}

fn lh(px: f32) -> iced::widget::text::LineHeight {
    iced::widget::text::LineHeight::Absolute(px.into())
}

/// A rounded section (`rounded-lg border border-border`) on the palette colour `fill` picks.
fn panel(t: &iced::Theme, fill: fn(&Palette) -> iced::Color) -> container::Style {
    let p = Palette::of(t);
    container::Style { background: Some(iced::Background::Color(fill(p))), text_color: Some(p.text), border: iced::Border { color: p.border, width: 1.0, radius: tokens::R2.into() }, ..Default::default() }
}

/// A rounded fill with no edge (the phrase box and its cells).
fn surface(color: iced::Color) -> container::Style {
    container::Style { background: Some(iced::Background::Color(color)), border: iced::border::rounded(tokens::R2), ..Default::default() }
}

/// A plain fill (the page behind the two sections).
fn surface_flat(color: iced::Color) -> container::Style {
    container::Style { background: Some(iced::Background::Color(color)), ..Default::default() }
}

/// The name field drawn as the name line: no fill and no edge until focused, then a faint underline-free box.
fn bare_input(t: &iced::Theme, status: iced::widget::text_input::Status) -> iced::widget::text_input::Style {
    let p = Palette::of(t);
    let base = style::input::style(p, status);
    let focused = matches!(status, iced::widget::text_input::Status::Focused { .. });
    iced::widget::text_input::Style {
        background: iced::Background::Color(iced::Color::TRANSPARENT),
        border: iced::Border { color: if focused { p.border_strong } else { iced::Color::TRANSPARENT }, width: 0.0, radius: 0.0.into() },
        placeholder: p.muted,
        value: p.text_strong,
        ..base
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Done,
    Current,
    Todo,
}

/// One step of the list (`Step` in `onboarding.tsx`): 48 px, the 28 px dot (green and empty when done, accent with the
/// number when current, a 2 px faint ring when to do), the label 16 px; the current row is selected and semibold.
fn step<'a>(n: &'a str, label: &'a str, state: Step) -> Element<'a, Msg> {
    let number = text(if state == Step::Done { "" } else { n }).size(tokens::FS_CAPTION).font(fonts::BOLD).style(move |t: &iced::Theme| {
        let p = Palette::of(t);
        iced::widget::text::Style { color: Some(if state == Step::Todo { p.muted } else { iced::Color::WHITE }) }
    });
    let dot = container(number).center(28).style(move |t: &iced::Theme| {
        let p = Palette::of(t);
        let (fill, ring) = match state {
            Step::Done => (Some(p.success), None),
            Step::Current => (Some(p.accent), None),
            Step::Todo => (None, Some(p.faint)),
        };
        container::Style {
            background: fill.map(iced::Background::Color),
            border: iced::Border { color: ring.unwrap_or(iced::Color::TRANSPARENT), width: if ring.is_some() { 2.0 } else { 0.0 }, radius: 14.0.into() },
            ..Default::default()
        }
    });
    let current = state == Step::Current;
    let label = text(label).size(tokens::FS_BODY).line_height(lh(22.0)).font(if current { fonts::SEMIBOLD } else { fonts::MEDIUM }).style(if current { style::text::strong } else { style::text::muted });
    container(row![dot, label].spacing(14).align_y(Alignment::Center))
        .padding([0.0, tokens::S3])
        .height(48)
        .center_y(48)
        .width(Length::Fill)
        .style(move |t: &iced::Theme| if current { surface(Palette::of(t).selected) } else { container::Style::default() })
        .into()
}
