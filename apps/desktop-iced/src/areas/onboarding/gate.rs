//! The screens before a profile is open (`gate.tsx`). No engine exists yet, so nothing here takes a `Cx`: the data
//! folder comes in explicitly ([`Gate::unlock`]) or is resolved the way `Services::startup` does
//! ([`Gate::from_not_started`]). Every blocking step (deriving the passphrase key, copying a profile, saving the
//! choice) runs off the UI thread. Nothing opens until a screen finishes, and the screens cannot be dismissed.

use std::path::PathBuf;
use std::sync::Arc;

use dissent_app::profile::{self, Choice, ChooserInfo, PortableLink, Unlock};
use dissent_app::Services;
use iced::widget::{button, column, container, row, text, Space};
use iced::{Element, Length, Task};

use super::{brand, callout, Strength};
use crate::boot::{Booted, NotStarted};
use crate::ui::style::button::Button as B;
use crate::ui::{fonts, modal, style, tokens, Palette};

/// The four ways to use a portable exe, in order (`OPTIONS`).
pub const OPTIONS: [(Choice, &str, &str, bool); 4] = [
    (Choice::Installed, "Use this computer's Dissent profile", "Opens the profile the installed Dissent app already uses here. Nothing is copied.", true),
    (
        Choice::Link,
        "Link as a new device (recommended for a USB stick)",
        "Gives this stick its own device key, which your installed Dissent approves and can remove later.",
        false,
    ),
    (
        Choice::Copy,
        "Copy my profile into this portable folder",
        "Makes a passphrase-protected copy of the installed profile. Both copies then share one device identity, so linking is safer.",
        true,
    ),
    (Choice::Fresh, "Start fresh / restore from recovery phrase", "Starts a new identity protected by a passphrase, or restores one from your recovery phrase.", false),
];

/// The text an option that needs the installed profile shows when there is none.
pub const NO_INSTALLED: &str = "No Dissent profile was found on this computer, so this option is not available.";
pub const MISMATCH: &str = "The two passphrases don’t match.";
pub const COPYING: &str = "Copying your profile. This can take a minute. Dissent starts when it is done.";

/// A portable profile waiting for its device grant. Shared, since messages are cloned.
#[derive(Clone)]
pub struct Link(Arc<PortableLink>);

impl std::fmt::Debug for Link {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Link")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Screen {
    Chooser { installed_profile: bool },
    /// `creating`: a new profile (passphrase twice, strength hint). `copying`: a copy of the installed profile.
    Unlock { creating: bool, copying: bool },
    /// The new device's link code, for the installed app to approve.
    Link { code: String },
    SecondInstance,
    Failed(String),
}

/// What the gate asks the app to do.
#[derive(Clone, Debug)]
pub enum Out {
    /// The profile is open and its engine runs: carry on as after `boot::start`.
    Booted(Booted),
    /// The choice was saved: start the app again so it opens in that mode (`std::process::Command` on the exe, then
    /// exit).
    Restart,
    Quit,
    Toast(String),
}

/// What a passphrase unlocked.
#[derive(Clone, Debug)]
pub enum Unlocked {
    Started(Booted),
    Link(Link, String),
}

#[derive(Clone, Debug)]
pub enum Msg {
    Pick(Choice),
    Picked(Result<(), String>),
    Pass(String),
    Again(String),
    Submit,
    Unlocked(Result<Unlocked, String>),
    CopyCode,
    Grant(String),
    Finish,
    Linked(Result<Booted, String>),
    Quit,
    Out(Out),
}

pub struct Gate {
    screen: Screen,
    data_dir: Option<PathBuf>,
    pass: String,
    again: String,
    grant: String,
    error: Option<String>,
    note: Option<String>,
    busy: bool,
    link: Option<Link>,
    icons: crate::ui::icons::Icons,
}

impl std::fmt::Debug for Gate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never the passphrases.
        f.debug_struct("Gate").field("screen", &self.screen).field("data_dir", &self.data_dir).finish_non_exhaustive()
    }
}

async fn start(services: Arc<Services>) -> Result<Booted, String> {
    let engine = services.start_engine().await.map_err(|e| e.to_string())?;
    Ok(Booted { engine, generation: services.generation(), services: Some(services) })
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tokio::task::spawn_blocking(f).await.map_err(|e| e.to_string())
}

impl Gate {
    fn new(screen: Screen, data_dir: Option<PathBuf>) -> Self {
        Self { screen, data_dir, pass: String::new(), again: String::new(), grant: String::new(), error: None, note: None, busy: false, link: None, icons: crate::ui::icons::Icons::new() }
    }

    /// The gate for a start that did not open a profile. Resolves the data folder and the chooser's facts the way
    /// `Services::startup` does (a few file checks).
    pub fn from_not_started(why: &NotStarted) -> Self {
        let dir = || profile::data_dir(profile::mode()).ok();
        match why {
            NotStarted::ChooseProfile => Self::chooser(profile::chooser_info()),
            NotStarted::NeedsPassphrase => match dir() {
                Some(d) => Self::unlock(d),
                None => Self::failed("Dissent cannot find its data folder.".into()),
            },
            NotStarted::CopyPending => match dir() {
                Some(d) => Self::new(Screen::Unlock { creating: true, copying: true }, Some(d)),
                None => Self::failed("Dissent cannot find its data folder.".into()),
            },
            NotStarted::SecondInstance => Self::new(Screen::SecondInstance, None),
            NotStarted::Failed(e) => Self::failed(e.clone()),
        }
    }

    pub fn chooser(info: ChooserInfo) -> Self {
        Self::new(Screen::Chooser { installed_profile: info.installed_profile }, None)
    }

    /// The passphrase screen for the portable profile in `data_dir`: new or existing, and a copy when the saved choice
    /// is Copy.
    pub fn unlock(data_dir: PathBuf) -> Self {
        let creating = profile::is_new_profile(&data_dir);
        let copying = creating && profile::choice() == Some(Choice::Copy);
        Self::new(Screen::Unlock { creating, copying }, Some(data_dir))
    }

    pub fn failed(text: String) -> Self {
        Self::new(Screen::Failed(text), None)
    }

    pub fn screen(&self) -> &Screen {
        &self.screen
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn busy(&self) -> bool {
        self.busy
    }

    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::Pick(choice) => {
                if self.busy {
                    return Task::none();
                }
                self.busy = true;
                self.error = None;
                Task::perform(async move { blocking(move || profile::choose(choice).map_err(|e| e.to_string())).await? }, Msg::Picked)
            }
            Msg::Picked(Ok(())) => Task::done(Msg::Out(Out::Restart)),
            Msg::Picked(Err(e)) | Msg::Linked(Err(e)) => {
                self.busy = false;
                self.error = Some(e);
                Task::none()
            }
            Msg::Pass(p) => {
                self.pass = p;
                Task::none()
            }
            Msg::Again(p) => {
                self.again = p;
                Task::none()
            }
            Msg::Submit => {
                let Screen::Unlock { creating, copying } = self.screen else { return Task::none() };
                let Some(dir) = self.data_dir.clone() else { return Task::none() };
                if self.busy || self.pass.is_empty() {
                    return Task::none();
                }
                self.error = None;
                if creating {
                    if Strength::of(&self.pass) == Strength::Short {
                        self.error = Some(Strength::Short.text());
                        return Task::none();
                    }
                    if self.pass != self.again {
                        self.error = Some(MISMATCH.into());
                        return Task::none();
                    }
                }
                self.busy = true;
                self.note = copying.then(|| COPYING.into());
                let pass = std::mem::take(&mut self.pass);
                self.again.clear();
                Task::perform(
                    async move {
                        match profile::unlock_portable(&dir, pass).await.map_err(|e| e.to_string())? {
                            Unlock::Open(services) => start(services).await.map(Unlocked::Started),
                            Unlock::Link(link) => {
                                let link = Arc::new(*link);
                                let for_code = link.clone();
                                let code = blocking(move || for_code.code().map_err(|e| e.to_string())).await??;
                                Ok(Unlocked::Link(Link(link), code))
                            }
                        }
                    },
                    Msg::Unlocked,
                )
            }
            Msg::Unlocked(result) => {
                self.busy = false;
                self.note = None;
                match result {
                    Ok(Unlocked::Started(booted)) => Task::done(Msg::Out(Out::Booted(booted))),
                    Ok(Unlocked::Link(link, code)) => {
                        self.link = Some(link);
                        self.screen = Screen::Link { code };
                        Task::none()
                    }
                    Err(e) => {
                        self.error = Some(e);
                        Task::none()
                    }
                }
            }
            Msg::CopyCode => match &self.screen {
                Screen::Link { code } => Task::batch([iced::clipboard::write(code.clone()), Task::done(Msg::Out(Out::Toast("Link code copied".into())))]),
                _ => Task::none(),
            },
            Msg::Grant(g) => {
                self.grant = g;
                Task::none()
            }
            Msg::Finish => {
                let grant = self.grant.trim().to_string();
                let Some(Link(link)) = self.link.clone() else { return Task::none() };
                if self.busy || grant.is_empty() {
                    return Task::none();
                }
                self.busy = true;
                self.error = None;
                Task::perform(
                    async move {
                        let services = blocking(move || link.finish(&grant).map_err(|e| e.to_string())).await??;
                        start(services).await
                    },
                    Msg::Linked,
                )
            }
            Msg::Linked(Ok(booted)) => {
                self.busy = false;
                Task::done(Msg::Out(Out::Booted(booted)))
            }
            Msg::Quit => Task::done(Msg::Out(Out::Quit)),
            Msg::Out(_) => Task::none(),
        }
    }

    pub fn view(&self) -> Element<'_, Msg> {
        let lh = |px: f32| iced::widget::text::LineHeight::Absolute(px.into());
        // `h1 text-title font-bold` and a plain `p text-muted-foreground` (the body size).
        let title = |t: &'static str| text(t).size(tokens::FS_TITLE).line_height(lh(30.0)).font(fonts::BOLD).style(style::text::strong);
        let muted = |t: &'static str| text(t).size(tokens::FS_BODY).line_height(lh(22.0)).style(style::text::muted);
        let mut card = column![].spacing(tokens::S3);
        match &self.screen {
            Screen::Chooser { installed_profile } => {
                card = card.push(brand()).push(title("How do you want to use Dissent here?"));
                card = card.push(muted("This choice is saved next to Dissent.exe. You can run this exe on another computer and choose again there."));
                for (choice, name, sentence, needs_installed) in OPTIONS {
                    let missing = needs_installed && !installed_profile;
                    // `grid gap-s-1 rounded-lg border border-border-strong bg-sidebar p-s-4 hover:bg-hover disabled:opacity-55`.
                    let body = column![
                        text(name).size(tokens::FS_UI).line_height(lh(20.0)).font(fonts::SEMIBOLD).style(style::text::strong),
                        text(if missing { NO_INSTALLED } else { sentence }).size(tokens::FS_META).line_height(lh(16.0)).style(style::text::muted),
                    ]
                    .spacing(tokens::S1);
                    card = card.push(
                        button(body)
                            .on_press_maybe((!missing && !self.busy).then_some(Msg::Pick(choice)))
                            .width(Length::Fill)
                            .padding(tokens::S4)
                            .style(|t: &iced::Theme, s: button::Status| {
                                let p = Palette::of(t);
                                let disabled = s == button::Status::Disabled;
                                let hovered = matches!(s, button::Status::Hovered | button::Status::Pressed);
                                let alpha = |c: iced::Color| if disabled { c.scale_alpha(0.55) } else { c };
                                button::Style {
                                    background: Some(iced::Background::Color(if hovered { p.hover } else { p.sidebar })),
                                    text_color: alpha(p.text_strong),
                                    border: iced::Border { color: alpha(p.border_strong), width: 1.0, radius: tokens::R2.into() },
                                    ..Default::default()
                                }
                            }),
                    );
                }
            }
            Screen::Unlock { creating, copying } => {
                let (creating, copying) = (*creating, *copying);
                card = card.push(brand()).push(title(if copying {
                    "Copy your profile"
                } else if creating {
                    "Create a passphrase"
                } else {
                    "Unlock Dissent"
                }));
                card = card.push(muted(if copying {
                    "This copies the profile of the installed Dissent into the DissentData folder next to Dissent.exe, under a new passphrase. Close the installed Dissent first."
                } else if creating {
                    "This portable profile is locked with a passphrase. Its data is kept in the DissentData folder next to Dissent.exe."
                } else {
                    "Enter the passphrase for this portable profile."
                }));
                card = card.push(modal::input("", &self.pass).id("gate-passphrase").secure(true).on_input(Msg::Pass).on_submit(Msg::Submit));
                if creating {
                    card = card.push(text(Strength::of(&self.pass).text()).size(tokens::FS_BODY).line_height(lh(22.0)).style(style::text::muted));
                    card = card.push(modal::input("", &self.again).secure(true).on_input(Msg::Again).on_submit(Msg::Submit));
                    card = card.push(callout(&self.icons, true, "Keep this safe. Without it this portable profile can’t be opened."));
                }
                if copying {
                    card = card.push(callout(&self.icons, true, "Both copies now share one device identity. Linking a new device is safer for a USB stick."));
                }
            }
            Screen::Link { code } => {
                card = card.push(title("Link this device"));
                card = card.push(muted("On the computer with your installed Dissent, open Settings, then Devices. Under \"Approve a new device\", paste this code and press Approve. It gives you a grant."));
                card = card.push(
                    row![
                        modal::input("", code).font(fonts::MONO).size(tokens::FS_META),
                        modal::btn("Copy code", Some(Msg::CopyCode), B::Outline),
                    ]
                    .spacing(tokens::S2)
                    .align_y(iced::Alignment::Center),
                );
                card = card.push(muted("Paste the grant it gives you below. This device then gets its own key, and you can remove it from the Devices list at any time."));
                card = card.push(modal::input("Paste the grant here", &self.grant).on_input(Msg::Grant).on_submit(Msg::Finish));
            }
            Screen::SecondInstance => {
                card = card.push(brand()).push(title("Dissent is already open"));
                card = card.push(muted("This profile is open in another Dissent window. Switch to that window, or close it and start Dissent again."));
            }
            Screen::Failed(e) => {
                card = card.push(brand()).push(title("Dissent could not start"));
                card = card.push(text(e).size(tokens::FS_BODY).line_height(lh(22.0)).style(style::text::danger));
            }
        }
        // The error and status lines (`p role="alert"`, `p role="status"`) are there even when empty.
        // An empty line takes no room here, so the gaps it would leave go above the button instead.
        let mut missing = 0.0;
        for (t, danger) in [(self.error.as_ref(), true), (self.note.as_ref(), false)] {
            match t {
                Some(t) => card = card.push(line(t.as_str(), danger)),
                None => missing += tokens::S3,
            }
        }
        let action: Option<(&str, Msg)> = match &self.screen {
            Screen::Unlock { creating, copying } => Some((
                if *copying {
                    "Copy profile"
                } else if *creating {
                    "Create profile"
                } else {
                    "Unlock"
                },
                Msg::Submit,
            )),
            Screen::Link { .. } => Some(("Finish linking", Msg::Finish)),
            Screen::SecondInstance | Screen::Failed(_) => Some(("Quit", Msg::Quit)),
            Screen::Chooser { .. } => None,
        };
        let action_shown = action.is_some();
        if let Some((label, msg)) = action {
            // `mt-s-2 flex justify-end`.
            card = card.push(container(row![Space::new().width(Length::Fill), modal::btn(label, (!self.busy).then_some(msg), B::Primary)]).padding(iced::Padding { top: tokens::S2 + missing, ..iced::Padding::ZERO }));
        }
        // `w-[min(420px,100%)] gap-s-3 rounded-lg border bg-sidebar p-s-8` on `bg-rail p-s-4`, centred.
        // The chooser has no button: its empty error line is the last thing in the card.
        let bottom = if action_shown { tokens::S8 } else { tokens::S8 + tokens::S3 };
        let card = container(card).padding(iced::Padding { bottom, ..iced::Padding::new(tokens::S8) }).width(Length::Fixed(420.0)).style(|t: &iced::Theme| {
            let p = Palette::of(t);
            container::Style { background: Some(iced::Background::Color(p.sidebar)), text_color: Some(p.text), border: iced::Border { color: p.border, width: 1.0, radius: tokens::R2.into() }, ..Default::default() }
        });
        container(iced::widget::scrollable(container(card).center_x(Length::Fill).padding(tokens::S4)).direction(style::scroll::thin()).style(style::scroll::default))
            .center(Length::Fill)
            .style(|t: &iced::Theme| container::Style { background: Some(iced::Background::Color(Palette::of(t).rail)), ..Default::default() })
            .into()
    }
}

/// The error or status line under the fields.
fn line(t: &str, danger: bool) -> Element<'_, Msg> {
    text(t)
        .size(tokens::FS_BODY)
        .line_height(iced::widget::text::LineHeight::Absolute(22.into()))
        .style(if danger { style::text::danger } else { style::text::muted })
        .into()
}
