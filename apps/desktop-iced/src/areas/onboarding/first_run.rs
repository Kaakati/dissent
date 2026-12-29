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
use crate::ui::{fonts, modal, style, tokens};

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

    pub fn view<'a>(&'a self, _cx: &Cx<'a>) -> Element<'a, Msg> {
        if !self.open {
            return Space::new().into();
        }
        let left = column![
            brand(),
            Space::new().height(tokens::S10),
            text("You are your key, not an account.").size(44).font(fonts::BOLD).style(style::text::strong),
            text("No sign-up, email or phone number. Your identity was just created on this device, and no company keeps a list of users.").size(17).style(style::text::muted),
            Space::new().height(Length::Fill),
            step("1", "Pick a display name", false),
            step("2", "Save your recovery phrase", true),
            step("3", "Join a server or add a contact", false),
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
        // The React card is one row (avatar, name and tag, help text) in a 960 px column. Here the name is also an input
        // and the picture a button, so the name gets the row's width and the button and help text go under it.
        let name = column![
            text_input("Set a display name later", &self.name).id(iced::widget::Id::new(NAME_ID)).on_input(Msg::Name).size(17).padding(8).width(Length::Fill).style(style::input::default),
            text(tag).size(tokens::FS_UI).font(iced::Font::MONOSPACE).style(style::text::muted),
        ]
        .spacing(tokens::S1)
        .width(Length::Fill);
        let picture = button(text(if self.picture_busy { "Saving…" } else { "Choose picture" }).size(tokens::FS_UI))
            .on_press_maybe((!self.picture_busy).then_some(Msg::ChoosePicture))
            .padding([10.0, tokens::S4])
            .style(style::button::outline);
        let profile = container(
            column![
                row![Avatar::new(seed, shown).size(AvatarSize::Lg), name].spacing(tokens::S4).align_y(Alignment::Center),
                row![
                    picture,
                    text("Names can repeat. The tag after the dot comes from your key, so people can tell you apart.").size(tokens::FS_UI).style(style::text::muted).width(Length::Fill),
                ]
                .spacing(tokens::S4)
                .align_y(Alignment::Center),
            ]
            .spacing(tokens::S3),
        )
        .padding([tokens::S4, tokens::S5])
        .width(Length::Fill)
        .style(style::container::card);

        let words = self.words().unwrap_or(&[]);
        let mut grid = column![].spacing(10);
        for chunk in words.chunks(4).enumerate() {
            let (r, chunk) = chunk;
            grid = grid.push(row(chunk.iter().enumerate().map(|(i, w)| {
                container(row![text(format!("{}", r * 4 + i + 1)).size(tokens::FS_CAPTION).style(style::text::faint).width(22), text(w).size(tokens::FS_BODY).font(iced::Font::MONOSPACE).style(style::text::strong)].spacing(tokens::S3).align_y(Alignment::Center))
                    .padding([14.0, tokens::S4])
                    .width(Length::Fill)
                    .style(style::container::card)
                    .into()
            }))
            .spacing(10));
        }
        let mut actions = row![
            checkbox(self.saved).label("I wrote these words down somewhere safe").on_toggle(Msg::Saved).text_size(tokens::FS_UI).style(style::checkbox::default).width(Length::Fill),
            button(text("Copy").size(tokens::FS_UI)).on_press_maybe((!words.is_empty()).then_some(Msg::Copy)).padding([12.0, tokens::S4]).style(style::button::outline),
        ]
        .spacing(tokens::S3)
        .align_y(Alignment::Center);
        let ready = self.saved && !self.busy;
        if self.guardians {
            actions = actions.push(
                button(text("Continue and recover with guardians").size(tokens::FS_UI)).on_press_maybe(ready.then_some(Msg::Continue { guardians: true })).padding([12.0, tokens::S4]).style(style::button::outline),
            );
        }
        actions = actions.push(button(text("Continue").size(tokens::FS_UI).font(fonts::SEMIBOLD)).on_press_maybe(ready.then_some(Msg::Continue { guardians: false })).padding([12.0, tokens::S6]).style(style::button::primary));

        let mut right = column![
            profile,
            text("Your recovery phrase").size(29).font(fonts::BOLD).style(style::text::strong),
            text(format!("With these {} words you can restore yourself on a new computer. Nobody else holds a copy, so nobody can recover it for you.", words.len())).size(tokens::FS_BODY).style(style::text::muted),
            grid,
            callout(true, "Anyone with these words controls your identity. Keep them offline and never share them."),
            actions,
        ]
        .spacing(tokens::S6)
        .max_width(960.0);
        if let Some(e) = &self.error {
            right = right.push(text(e).size(tokens::FS_UI).style(style::text::danger));
        }
        right = right.push(
            row![
                text("Already have an identity?").size(tokens::FS_BODY).style(style::text::muted),
                button(text("Restore from a recovery phrase").size(tokens::FS_BODY)).on_press(Msg::OpenRestore).padding(0).style(style::button::link),
                text("or").size(tokens::FS_BODY).style(style::text::muted),
                button(text("link this computer to it").size(tokens::FS_BODY)).on_press(Msg::OpenLink).padding(0).style(style::button::link),
            ]
            .spacing(tokens::S2),
        );
        let right = container(iced::widget::scrollable(container(right).center_x(Length::Fill).padding([60.0, tokens::S6]))).width(Length::Fill).height(Length::Fill).style(style::container::card);
        // `grid-cols-[640px_minmax(0,1fr)]`: halves up to 640 px for the story, so a narrow window still leaves the right
        // side room for the name and the phrase.
        let left = container(left).width(Length::FillPortion(1)).max_width(640.0).height(Length::Fill).style(style::container::card);
        let page = container(row![left, right.width(Length::FillPortion(1))].spacing(tokens::S2)).padding(tokens::S2).width(Length::Fill).height(Length::Fill);

        let layers = match &self.dialog {
            Dialog::None => Vec::new(),
            Dialog::Restore { phrase, busy, error } => {
                let mut d = modal::dialog("Restore from a recovery phrase")
                    .description("Replaces the identity on this device with the one from the phrase.")
                    .push(text_editor(phrase).placeholder("24 recovery words, separated by spaces").on_action(Msg::RestoreEdit).height(90));
                if let Some(e) = error {
                    d = d.push(text(e).size(tokens::FS_SM).style(style::text::danger));
                }
                let d = d
                    .action(button(text("Cancel").size(tokens::FS_UI)).on_press(Msg::CloseDialog).padding([10.0, tokens::S5]).style(style::button::outline))
                    .action(button(text("Restore").size(tokens::FS_UI).font(fonts::SEMIBOLD)).on_press_maybe((!busy).then_some(Msg::Restore)).padding([10.0, tokens::S5]).style(style::button::primary));
                vec![modal::Layer::new(d, (!busy).then_some(Msg::CloseDialog))]
            }
            Dialog::Link { code, grant, busy, error } => {
                let mut d = modal::dialog("Link to an existing identity")
                    .description("Makes this computer a new device of an identity you already have. Its current, new identity is replaced.")
                    .push(text("On a device that has your identity, open Settings, then Devices. Under \"Approve a new device\", paste this code and press Approve. It gives you a grant.").size(tokens::FS_SM));
                d = match code {
                    None => d.push(text("Making a link code…").size(tokens::FS_SM).style(style::text::muted)),
                    Some(Err(e)) => d.push(text(e).size(tokens::FS_SM).style(style::text::danger)),
                    Some(Ok(c)) => d.push(text_input("", c).font(iced::Font::MONOSPACE).size(tokens::FS_META).padding(10).style(style::input::default)),
                };
                d = d.push(text_input("Paste the grant here", grant).on_input(Msg::Grant).on_submit(Msg::FinishLink).padding(10).style(style::input::default));
                if let Some(e) = error {
                    d = d.push(text(e).size(tokens::FS_SM).style(style::text::danger));
                }
                let ready = !busy && matches!(code, Some(Ok(_))) && !grant.trim().is_empty();
                let d = d
                    .action(button(text("Cancel").size(tokens::FS_UI)).on_press(Msg::CloseDialog).padding([10.0, tokens::S5]).style(style::button::outline))
                    .action(button(text("Finish linking").size(tokens::FS_UI).font(fonts::SEMIBOLD)).on_press_maybe(ready.then_some(Msg::FinishLink)).padding([10.0, tokens::S5]).style(style::button::primary));
                vec![modal::Layer::new(d, (!busy).then_some(Msg::CloseDialog))]
            }
        };
        modal::host(page, layers)
    }
}

fn step<'a>(n: &'a str, label: &'a str, current: bool) -> Element<'a, Msg> {
    let dot = container(text(n).size(tokens::FS_CAPTION).font(fonts::BOLD)).width(28).height(28).center_x(28).center_y(28).style(style::container::pill_of(if current {
        crate::ui::Pill::Accent
    } else {
        crate::ui::Pill::Neutral
    }));
    container(row![dot, text(label).size(tokens::FS_BODY).font(if current { fonts::SEMIBOLD } else { fonts::MEDIUM })].spacing(14).align_y(Alignment::Center))
        .padding([0.0, tokens::S3])
        .height(48)
        .center_y(48)
        .style(if current { style::container::card } else { |_: &iced::Theme| container::Style::default() })
        .into()
}
