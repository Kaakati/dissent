//! The first-run identity screen (`onboarding.tsx`), shown once while the engine reports `me.first_run`: the display
//! name and picture, the recovery phrase to write down, and two ways to bring an identity instead: restore from a
//! phrase, or link this install as a new device of one. The engine clears the flag on Continue; restoring or linking
//! replaces the engine ([`Out::EngineRestarted`]).

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use dissent_app::Services;
use dissent_core::{Engine, EngineEvent, MeView};
use iced::widget::button::Button;
use iced::widget::{column, container, responsive, row, text_editor, Space};
use iced::{Alignment, Element, Length, Task};

use super::{brand, callout};
use crate::areas::files::os::{Pick, PickFn};
use crate::areas::Cx;
use crate::boot::Booted;
use crate::ui::atoms::{
    button_with, display, field_checkbox, hero, input_inline, input_mono, label, lead, lh, scroll, surface, text_area, tip, Avatar, AvatarSize, ButtonKind, LabelScale, Scale, Surface, TipPosition, Tone, Typeset, Weight,
};
use crate::ui::icons::Icon;
use crate::ui::style::button::Button as B;
use crate::ui::{atoms, organisms, templates, tokens, Palette};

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

    /// The two columns at `width`: the story at [`LEFT_W`] while the right side keeps [`RIGHT_MIN`], narrower below that.
    fn page<'a>(&'a self, width: f32) -> Element<'a, Msg> {
        let icons = &self.icons;
        // The story (`px-[72px] py-20 gap-s-6`): the brand, the headline 40 px further down (`mt-s-10`), the lead, and
        // the steps at the bottom (`mt-auto`, 6 px apart).
        let left = column![
            brand(),
            Space::new().height(tokens::S4),
            hero("You are your key, not an account."),
            container(lead("No sign-up, email or phone number. Your identity was just created on this device, and no company keeps a list of users."))
                .max_width(440),
            // Someone who already has an identity is here to bring it back, not to read 24 new words: the way back sits
            // up front, beside the story, instead of in small links under the phrase.
            surface(
                column![
                    label("Already have an identity?", Scale::Body).weight(Weight::Semibold).tone(Tone::Strong),
                    label("Bring it to this computer instead of using the new one.", Scale::Ui).line_height(lh(20.0)).tone(Tone::Muted),
                    row![
                        atoms::btn_icon(icons, Icon::KeyRound, "Restore from phrase", Some(Msg::OpenRestore), B::Outline).padding([11.0, tokens::S4]),
                        atoms::btn_icon(icons, Icon::Link, "Link to another device", Some(Msg::OpenLink), B::Outline).padding([11.0, tokens::S4]),
                    ]
                    .spacing(tokens::S2)
                    .wrap()
                    .vertical_spacing(tokens::S2),
                ]
                .spacing(tokens::S2),
                Surface::Card,
            )
            .padding(tokens::S5)
            .max_width(480),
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
            input_inline("Set a display name later", &self.name).id(iced::widget::Id::new(NAME_ID)).on_input(Msg::Name).width(Length::Fill),
            label(tag, Scale::Ui).line_height(lh(20.0)).weight(Weight::Mono).tone(Tone::Muted),
        ]
        .width(Length::Fill);
        let avatar = tip(
            button_with(Avatar::new(seed, shown).size(AvatarSize::Md), ButtonKind::Ghost).on_press_maybe((!self.picture_busy).then_some(Msg::ChoosePicture)).padding(0),
            if self.picture_busy { "Saving…" } else { "Choose picture" },
            TipPosition::Top,
        );
        let help = label("Names can repeat. The tag after the dot comes from your key, so people can tell you apart.", Scale::Ui).line_height(lh(20.0)).tone(Tone::Muted);
        // Where the help beside it would leave the name under `NAME_MIN`, the help moves under the name.
        let left_w = (width - PAGE_GAPS - RIGHT_MIN - 2.0 * RIGHT_SIDE).clamp(0.0, LEFT_W);
        let card_inner = (width - PAGE_GAPS - left_w - 2.0 * RIGHT_SIDE).min(RIGHT_MAX) - 2.0 * tokens::S5;
        let one_row = card_inner - AVATAR_W - 2.0 * tokens::S4 - HELP_MAX >= NAME_MIN;
        let card: Element<'a, Msg> = if one_row {
            row![avatar, name, container(help).max_width(HELP_MAX)].spacing(tokens::S4).align_y(Alignment::Center).into()
        } else {
            row![avatar, column![name, help].spacing(tokens::S1).width(Length::Fill)].spacing(tokens::S4).align_y(Alignment::Center).into()
        };
        let profile = surface(card, Surface::Card).padding([tokens::S4, tokens::S5]).width(Length::Fill);

        // The phrase (`grid-cols-4 gap-2.5 rounded-lg bg-ink p-s-4`): 52 px cells on the sidebar surface, the number
        // right-aligned in 22 px, faint.
        let words = self.words().unwrap_or(&[]);
        let mut grid = column![].spacing(10);
        for (r, chunk) in words.chunks(4).enumerate() {
            grid = grid.push(
                row(chunk.iter().enumerate().map(|(i, w)| {
                    surface(
                        row![
                            label(format!("{}", r * 4 + i + 1), Scale::Caption).weight(Weight::Mono).tone(Tone::Faint).width(22).align_x(iced::alignment::Horizontal::Right),
                            label(w, Scale::Body).weight(Weight::Mono).tone(Tone::Strong),
                        ]
                        .spacing(tokens::S3)
                        .align_y(Alignment::Center),
                        Surface::Patch(|p| p.sidebar, tokens::R2),
                    )
                    .padding([0.0, tokens::S4])
                    .height(52)
                    .center_y(52)
                    .width(Length::Fill)
                    .into()
                }))
                .spacing(10),
            );
        }
        let grid = surface(grid, Surface::Patch(|p| p.ink, tokens::R2)).padding(tokens::S4).width(Length::Fill);

        // The actions (`gap-s-3`): the box and its label take the room left, then 44 px buttons.
        let tall = |b: Button<'a, Msg>| b.padding([13.0, tokens::S5]);
        let mut actions = row![
            field_checkbox(self.saved)
                .label("I wrote these words down somewhere safe")
                .on_toggle(Msg::Saved)
                .spacing(tokens::S3)
                .label_scale(Scale::Ui)
                .text_line_height(lh(20.0))
                .width(Length::Fill),
            tall(atoms::btn_icon(icons, Icon::Copy, "Copy", (!words.is_empty()).then_some(Msg::Copy), B::Outline)),
        ]
        .spacing(tokens::S3)
        .align_y(Alignment::Center);
        let ready = self.saved && !self.busy;
        if self.guardians {
            actions = actions.push(tall(atoms::btn("Continue and recover with guardians", ready.then_some(Msg::Continue { guardians: true }), B::Outline)));
        }
        actions = actions.push(atoms::btn("Continue", ready.then_some(Msg::Continue { guardians: false }), B::Primary).padding([13.0, tokens::S6]));

        let mut right = column![
            display("Your recovery phrase"),
            label(format!("With these {} words you can restore yourself on a new computer. Nobody else holds a copy, so nobody can recover it for you.", words.len()), Scale::Body)
                .line_height(lh(22.0))
                .tone(Tone::Muted),
            grid,
            callout(icons, true, "Anyone with these words controls your identity. Keep them offline and never share them."),
            actions,
        ]
        .spacing(tokens::S6);
        if let Some(e) = &self.error {
            right = right.push(label(e, Scale::Ui).tone(Tone::Danger));
        }
        // The right side (`items-center gap-s-6 py-[60px] bg-chat`): the profile card and the phrase column, each at most
        // 960 px wide, centred.
        let right = column![profile, right].spacing(tokens::S6).max_width(RIGHT_MAX);
        let right = surface(scroll(container(right).center_x(Length::Fill).padding([60.0, RIGHT_SIDE])), Surface::Section(|p| p.chat)).width(Length::Fill).height(Length::Fill);
        // `grid-cols-[640px_minmax(0,1fr)] gap-s-2 bg-rail p-s-2`.
        let left = surface(left, Surface::Section(|p| p.sidebar)).width(left_w).height(Length::Fill);
        surface(row![left, right].spacing(tokens::S2), Surface::Patch(|p| p.rail, 0.0)).padding(tokens::S2).width(Length::Fill).height(Length::Fill).into()
    }

    pub fn view<'a>(&'a self, _cx: &Cx<'a>) -> Element<'a, Msg> {
        if !self.open {
            return Space::new().into();
        }
        let icons = &self.icons;
        // The width decides the layout, so the name keeps room to type in down to the smallest window.
        let page = responsive(move |size| self.page(size.width));
        let layers = match &self.dialog {
            Dialog::None => Vec::new(),
            Dialog::Restore { phrase, busy, error } => {
                // `RestoreForm`: a three-row textarea, then its own footer band with Cancel (outline) and Restore.
                let mut d = organisms::dialog("Restore from a recovery phrase")
                    .description("Replaces the identity on this device with the one from the phrase.")
                    .close(icons, Msg::CloseDialog)
                    .push(
                        text_area(phrase).placeholder("24 recovery words, separated by spaces").on_action(Msg::RestoreEdit),
                    );
                // A live count, so a missing or extra word shows while pasting rather than as an error after Restore.
                let n = phrase.text().split_whitespace().count();
                let (count, tone) = match n {
                    0 => ("Paste or type all 24 words, in order.".to_string(), Tone::Muted),
                    PHRASE_WORDS => ("24 of 24 words".to_string(), Tone::Success),
                    n if n > PHRASE_WORDS => (format!("{n} words: a recovery phrase has 24"), Tone::Danger),
                    n => (format!("{n} of 24 words"), Tone::Muted),
                };
                d = d.push(label(count, Scale::Sm).tone(tone));
                if *busy {
                    d = d.push(label("Restoring your identity…", Scale::Sm).tone(Tone::Muted));
                }
                if let Some(e) = error {
                    d = d.push(label(e, Scale::Sm).tone(Tone::Danger));
                }
                let ready = !busy && n == PHRASE_WORDS;
                let d = d.action(atoms::btn("Cancel", Some(Msg::CloseDialog), B::Outline)).action(atoms::btn("Restore", ready.then_some(Msg::Restore), B::Primary));
                vec![organisms::Layer::new(d, (!busy).then_some(Msg::CloseDialog))]
            }
            Dialog::Link { code, grant, busy, error } => {
                let mut d = organisms::dialog("Link to an existing identity")
                    .description("Makes this computer a new device of an identity you already have. Its current, new identity is replaced.")
                    .close(icons, Msg::CloseDialog)
                    .push(label("On a device that has your identity, open Settings, then Devices. Under \"Approve a new device\", paste this code and press Approve. It gives you a grant.", Scale::Ui).line_height(lh(20.0)));
                d = match code {
                    None => d.push(label("Making a link code…", Scale::Sm).tone(Tone::Muted)),
                    Some(Err(e)) => d.push(label(e, Scale::Sm).tone(Tone::Danger)),
                    Some(Ok(c)) => d.push(input_mono::<Msg>("", c)),
                };
                d = d.push(atoms::input("Paste the grant here", grant).on_input(Msg::Grant).on_submit(Msg::FinishLink));
                if let Some(e) = error {
                    d = d.push(label(e, Scale::Sm).tone(Tone::Danger));
                }
                let ready = !busy && matches!(code, Some(Ok(_))) && !grant.trim().is_empty();
                let d = d.action(atoms::btn("Cancel", Some(Msg::CloseDialog), B::Outline)).action(atoms::btn("Finish linking", ready.then_some(Msg::FinishLink), B::Primary));
                vec![organisms::Layer::new(d, (!busy).then_some(Msg::CloseDialog))]
            }
        };
        templates::host(page, layers)
    }
}

/// The right side's padding left and right, so its content never runs into the window's edge.
const RIGHT_SIDE: f32 = tokens::S8;

/// How many words a recovery phrase has (32 bytes of entropy; `mnemonic::import` takes only this length).
const PHRASE_WORDS: usize = 24;

/// The story column's width (`grid-cols-[640px_minmax(0,1fr)]`), the most the right side's content takes, and the
/// page's padding and gap (`p-s-2 gap-s-2`).
const LEFT_W: f32 = 640.0;
const RIGHT_MAX: f32 = 960.0;
const PAGE_GAPS: f32 = 3.0 * tokens::S2;
/// The right side never gets narrower than this, so the name input keeps [`NAME_MIN`] beside the avatar: at 1024 px the
/// story gives way rather than the name.
const RIGHT_MIN: f32 = 420.0;
/// The room the name needs to type in, the help's widest (`max-w-[380px]`) and the avatar button.
const NAME_MIN: f32 = 300.0;
const HELP_MAX: f32 = 380.0;
const AVATAR_W: f32 = 32.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Done,
    Current,
    Todo,
}

/// One step of the list (`Step` in `onboarding.tsx`): 48 px, the 28 px dot (green and empty when done, accent with the
/// number when current, a 2 px faint ring when to do), the label 16 px; the current row is selected and semibold.
fn step<'a>(n: &'a str, name: &'a str, state: Step) -> Element<'a, Msg> {
    let ink: fn(&Palette) -> iced::Color = if state == Step::Todo { |p| p.muted } else { |p| p.on_accent };
    let number = label(if state == Step::Done { "" } else { n }, Scale::Caption).weight(Weight::Bold).tone(Tone::Of(ink));
    let look = match state {
        Step::Done => Surface::Patch(|p| p.success, 14.0),
        Step::Current => Surface::Patch(|p| p.accent, 14.0),
        Step::Todo => Surface::Hoop(|p| p.faint, 2.0, 14.0),
    };
    let dot = surface(number, look).center(28);
    let current = state == Step::Current;
    let name = label(name, Scale::Body).line_height(lh(22.0)).weight(if current { Weight::Semibold } else { Weight::Medium }).tone(if current { Tone::Strong } else { Tone::Muted });
    let content = row![dot, name].spacing(14).align_y(Alignment::Center);
    let line = if current { surface(content, Surface::Patch(|p| p.selected, tokens::R2)) } else { container(content) };
    line.padding([0.0, tokens::S3]).height(48).center_y(48).width(Length::Fill).into()
}
