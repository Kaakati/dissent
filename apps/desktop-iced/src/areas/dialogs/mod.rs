//! Dialogs: the external-link confirm, the confirms for `dissent://` links (join a server, add a contact), the
//! disclaimer gate, the picture lightbox, and the plain error and About dialogs. A port of
//! `components/dialogs/external-link.tsx`, `deep-link-dialog.tsx`, `lib/deep-link.ts` and
//! `components/startup/disclaimer.tsx` on the area contract in `areas/mod.rs`. Wiring: `WIRING.md`.
//!
//! Dialogs stack: the newest is on top and the ones under it are inert. A dialog acts only when its button is pressed;
//! opening one never joins, adds or opens anything.
//!
//! The disclaimer, error and About dialogs and the external-link confirm need no engine, so they also run before the
//! engine exists: send those messages through [`State::update_free`] and draw with [`State::over`]. The rest need a
//! [`Cx`].

pub mod route;
mod view;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod shots;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use dissent_core::{Engine, InvitePreviewView};
use dissent_ui_model::links::MessageLink;
use iced::keyboard::{self, key::Named, Key};
use iced::{Element, Subscription, Task};

use self::route::Route;
use super::files::os::{Open, Opener, Pick, PickFn};
use super::Cx;
use crate::ui::images::{ImageCache, ImageKind, Loaded as ImageLoaded};

/// The notice as shipped.
pub const DISCLAIMER: &str = include_str!("../../../../../DISCLAIMER.md");

/// The plain-words summary shown above the notice at the gate.
pub const SUMMARY: [&str; 6] = [
    "Dissent is free, open-source software. It is peer-to-peer: people connect directly from their own devices.",
    "Nobody operates or moderates the network. The developers run no central server and are not a service provider.",
    "Messages, calls and files are end-to-end encrypted. The developers cannot see, remove or block anything anyone shares.",
    "You are responsible for what you share and for the communities you run, and for following the law where you are.",
    "The software comes with no warranty of any kind. To the extent the law allows, the developers are not liable for any loss or damage from using it.",
    "You agree to hold the developers harmless from claims that arise from how you use it.",
];

/// The lightbox's zoom steps.
pub const ZOOMS: [f32; 6] = [0.5, 0.75, 1.0, 1.5, 2.0, 3.0];
/// Pictures the lightbox keeps decoded: the shown one and its neighbours.
const LIGHTBOX_BYTES: usize = 3 * 2560 * 2560 * 4;

/// What the area asks the app to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Out {
    Toast(String),
    /// Show this server (its invite was for a server this device is in, or it was just joined).
    OpenServer(String),
    /// Open the DM with this user.
    OpenDm { peer: String, name: String },
    /// Go to the message; when it is not on this device, toast [`route::MESSAGE_MISSING`].
    OpenMessage(MessageLink),
    /// A recovery link: the recovery flows.
    Recovery(String),
    /// A device link: Settings › Devices with the code filled in.
    OpenDevices(String),
    /// The person accepted the disclaimer: carry on starting.
    DisclaimerAccepted,
    /// Quit the app (Quit on the disclaimer gate).
    Quit,
}

/// A picture the lightbox can show: a sealed path the engine opens (`open_picture`), with its file name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub path: PathBuf,
    pub name: String,
}

#[derive(Clone, Debug)]
pub enum Kind {
    External { href: String, claimed: Option<String>, hidden_ip: bool, busy: bool },
    Invite { link: String, preview: Option<Result<Arc<InvitePreviewView>, String>>, busy: bool, error: Option<String> },
    Contact { link: String, id: String, name: Option<String>, safety: Option<String>, is_contact: bool, busy: bool, error: Option<String> },
    /// `gate`: at first launch or after the notice changed, with the checkbox, Quit and Continue. Otherwise the notice
    /// with Close (Settings › About). `data_dir` is where acceptance is stored.
    Disclaimer { gate: bool, data_dir: Option<PathBuf>, checked: bool, busy: bool, error: Option<String> },
    Lightbox { pictures: Vec<Picture>, index: usize, zoom: usize },
    Error { title: String, text: String },
    About { version: String },
}

#[derive(Clone, Debug)]
pub struct Dialog {
    /// Names the dialog to its finished work, so a reply for a closed one is dropped.
    pub id: u64,
    pub kind: Kind,
}

/// A lightbox key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nav {
    Prev,
    Next,
    ZoomIn,
    ZoomOut,
    ZoomReset,
}

#[derive(Clone, Debug)]
pub enum Msg {
    /// A link was clicked; `label` is its text (for the mismatched-site warning).
    OpenLink { href: String, label: String },
    /// A `dissent://` link from the OS.
    DeepLink(String),
    /// At start: show the gate unless this notice was accepted in `data_dir`.
    RequireDisclaimer { data_dir: PathBuf },
    DisclaimerNeeded(u64, bool),
    /// The notice, read only.
    ShowDisclaimer,
    DisclaimerChecked(bool),
    AcceptDisclaimer,
    DisclaimerSaved(u64, Result<(), String>),
    Quit,
    ShowError { title: String, text: String },
    ShowAbout,
    /// Show `pictures`, starting at `index`.
    Lightbox { pictures: Vec<Picture>, index: usize },
    Nav(Nav),
    SavePicture,
    PictureSaved(Result<Option<PathBuf>, String>),
    Image(ImageLoaded),
    CopyLink,
    OpenExternal,
    Opened(u64, Result<(), String>),
    Preview(u64, Result<Arc<InvitePreviewView>, String>),
    Join,
    Joined(u64, Result<String, String>),
    OpenServer,
    ContactRead(u64, Option<String>, Option<String>, bool),
    SendRequest,
    RequestSent(u64, Result<(), String>),
    MessageContact,
    /// Close the top dialog (Cancel, Close, Esc). The disclaimer gate does not close.
    Close,
    Out(Out),
}

pub struct State {
    stack: Vec<Dialog>,
    next_id: u64,
    pictures: ImageCache,
    opener: Opener,
    picker: PickFn,
    /// "Last updated: …", for the disclaimer's description.
    updated_line: String,
    icons: crate::ui::icons::Icons,
}

impl Default for State {
    fn default() -> Self {
        Self::with_os(Opener::system(), super::files::os::system_pick)
    }
}

impl std::fmt::Debug for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("dialogs::State").field("stack", &self.stack).finish_non_exhaustive()
    }
}

fn spawn<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static, done: impl FnOnce(T) -> Msg + Send + 'static) -> Task<Msg> {
    Task::perform(async move { tokio::task::spawn_blocking(f).await }, move |r| match r {
        Ok(v) => done(v),
        Err(e) => Msg::Out(Out::Toast(e.to_string())),
    })
}

fn version() -> String {
    dissent_app::updates::current_version().to_string()
}

impl State {
    /// With the OS hooks given: tests pass fakes, so nothing real opens.
    pub fn with_os(opener: Opener, picker: PickFn) -> Self {
        Self {
            stack: Vec::new(),
            next_id: 0,
            pictures: ImageCache::with_budgets(LIGHTBOX_BYTES, 0),
            opener,
            picker,
            updated_line: format!("Last updated: {}", dissent_ui_model::disclaimer::updated(DISCLAIMER)),
            icons: crate::ui::icons::Icons::new(),
        }
    }

    pub fn is_open(&self) -> bool {
        !self.stack.is_empty()
    }

    /// The top dialog.
    pub fn top(&self) -> Option<&Dialog> {
        self.stack.last()
    }

    pub fn stack(&self) -> &[Dialog] {
        &self.stack
    }

    /// Whether the disclaimer gate is up: the app shows nothing else behind it that acts.
    pub fn gating(&self) -> bool {
        self.stack.iter().any(|d| matches!(d.kind, Kind::Disclaimer { gate: true, .. }))
    }

    /// The lightbox's shown picture, decoded, when it is cached.
    pub fn picture(&self, path: &Path) -> Option<&iced::widget::image::Handle> {
        self.pictures.get(ImageKind::Picture, path)
    }

    fn push(&mut self, kind: Kind) -> u64 {
        self.next_id += 1;
        self.stack.push(Dialog { id: self.next_id, kind });
        self.next_id
    }

    fn find(&mut self, id: u64) -> Option<&mut Kind> {
        self.stack.iter_mut().find(|d| d.id == id).map(|d| &mut d.kind)
    }

    fn top_kind(&mut self) -> Option<(u64, &mut Kind)> {
        self.stack.last_mut().map(|d| (d.id, &mut d.kind))
    }

    fn close(&mut self, id: u64) {
        self.stack.retain(|d| d.id != id);
    }

    /// The messages that need no engine. Returns `None` for one that does (the caller then needs [`State::update`]).
    pub fn update_free(&mut self, msg: Msg, hidden_ip: bool) -> Option<Task<Msg>> {
        Some(match msg {
            Msg::OpenLink { href, label } => match route::route(&href, &label) {
                Route::External { href, claimed } => {
                    self.push(Kind::External { href, claimed, hidden_ip, busy: false });
                    Task::none()
                }
                Route::Refused(text) => Task::done(Msg::Out(Out::Toast(text))),
                // A dissent:// link: the same as one from the OS.
                _ => return None,
            },
            Msg::RequireDisclaimer { data_dir } => {
                let updated = dissent_ui_model::disclaimer::updated(DISCLAIMER);
                let id = self.push(Kind::Disclaimer { gate: true, data_dir: Some(data_dir.clone()), checked: false, busy: false, error: None });
                // Up until the read says it was accepted: nothing slips past the gate while it reads.
                spawn(move || dissent_app::disclaimer::accepted(&data_dir).as_deref() != Some(updated.as_str()), move |needed| Msg::DisclaimerNeeded(id, needed))
            }
            Msg::DisclaimerNeeded(id, needed) => {
                if !needed && self.find(id).is_some() {
                    self.close(id);
                    return Some(Task::done(Msg::Out(Out::DisclaimerAccepted)));
                }
                Task::none()
            }
            Msg::ShowDisclaimer => {
                self.push(Kind::Disclaimer { gate: false, data_dir: None, checked: false, busy: false, error: None });
                Task::none()
            }
            Msg::DisclaimerChecked(on) => {
                if let Some((_, Kind::Disclaimer { checked, .. })) = self.top_kind() {
                    *checked = on;
                }
                Task::none()
            }
            Msg::AcceptDisclaimer => {
                let Some((id, Kind::Disclaimer { gate: true, data_dir: Some(dir), checked: true, busy, error })) = self.top_kind() else { return Some(Task::none()) };
                if *busy {
                    return Some(Task::none());
                }
                *busy = true;
                *error = None;
                let dir = dir.clone();
                let updated = dissent_ui_model::disclaimer::updated(DISCLAIMER);
                spawn(move || dissent_app::disclaimer::accept(&dir, &updated).map_err(|e| e.to_string()), move |r| Msg::DisclaimerSaved(id, r))
            }
            Msg::DisclaimerSaved(id, result) => match result {
                Ok(()) => {
                    self.close(id);
                    Task::done(Msg::Out(Out::DisclaimerAccepted))
                }
                Err(e) => {
                    if let Some(Kind::Disclaimer { busy, error, .. }) = self.find(id) {
                        *busy = false;
                        *error = Some(e);
                    }
                    Task::none()
                }
            },
            Msg::Quit => Task::done(Msg::Out(Out::Quit)),
            Msg::ShowError { title, text } => {
                self.push(Kind::Error { title, text });
                Task::none()
            }
            Msg::ShowAbout => {
                self.push(Kind::About { version: version() });
                Task::none()
            }
            Msg::CopyLink => match self.stack.last().map(|d| &d.kind) {
                Some(Kind::External { href, .. }) => Task::batch([iced::clipboard::write(href.clone()), Task::done(Msg::Out(Out::Toast("Link copied".into())))]),
                _ => Task::none(),
            },
            Msg::OpenExternal => {
                let opener = self.opener;
                let Some((id, Kind::External { href, busy, .. })) = self.top_kind() else { return Some(Task::none()) };
                if *busy {
                    return Some(Task::none());
                }
                // Checked again here: only what `external_url` accepts reaches the browser.
                let url = match dissent_app::links::external_url(href) {
                    Ok(url) => url.to_string(),
                    Err(e) => return Some(Task::done(Msg::Out(Out::Toast(e.to_string())))),
                };
                *busy = true;
                Task::perform(opener.run(Open::Url(url)), move |r| Msg::Opened(id, r))
            }
            Msg::Opened(id, result) => match result {
                Ok(()) => {
                    self.close(id);
                    Task::none()
                }
                Err(e) => {
                    if let Some(Kind::External { busy, .. }) = self.find(id) {
                        *busy = false;
                    }
                    Task::done(Msg::Out(Out::Toast(e)))
                }
            },
            Msg::Nav(nav) => {
                if let Some((_, Kind::Lightbox { pictures, index, zoom })) = self.top_kind() {
                    let n = pictures.len();
                    match nav {
                        Nav::Prev if n > 1 => (*index, *zoom) = ((*index + n - 1) % n, 2),
                        Nav::Next if n > 1 => (*index, *zoom) = ((*index + 1) % n, 2),
                        Nav::ZoomIn => *zoom = (*zoom + 1).min(ZOOMS.len() - 1),
                        Nav::ZoomOut => *zoom = zoom.saturating_sub(1),
                        Nav::ZoomReset => *zoom = 2,
                        _ => {}
                    }
                }
                return None; // The neighbours load with the engine.
            }
            Msg::Image(loaded) => {
                self.pictures.on_loaded(loaded);
                Task::none()
            }
            Msg::PictureSaved(result) => match result {
                Ok(Some(path)) => Task::done(Msg::Out(Out::Toast(format!("Saved to {}", path.display())))),
                Ok(None) => Task::none(),
                Err(e) => Task::done(Msg::Out(Out::Toast(e))),
            },
            Msg::Close => {
                if let Some(top) = self.stack.last() {
                    if !matches!(top.kind, Kind::Disclaimer { gate: true, .. }) {
                        self.stack.pop();
                    }
                }
                Task::none()
            }
            Msg::Out(_) => Task::none(),
            _ => return None,
        })
    }

    pub fn update(&mut self, msg: Msg, cx: &Cx) -> Task<Msg> {
        let hidden_ip = cx.services.is_some_and(|s| s.network_settings().hide_ip);
        let msg = match msg {
            // A click on a dissent:// link routes like one from the OS.
            Msg::OpenLink { href, label } if matches!(route::route(&href, &label), Route::Invite(_) | Route::Contact { .. } | Route::Message(_) | Route::Recovery(_) | Route::DeviceLink(_)) => Msg::DeepLink(href),
            other => other,
        };
        let nav = matches!(msg, Msg::Nav(_));
        let msg = match self.update_free(msg.clone(), hidden_ip) {
            Some(task) => return task,
            None if nav => return self.load_lightbox(cx.engine),
            None => msg,
        };
        let engine = cx.engine.clone();
        match msg {
            Msg::DeepLink(raw) => match route::deep(&raw) {
                Route::Invite(link) => {
                    let id = self.push(Kind::Invite { link: link.clone(), preview: None, busy: false, error: None });
                    Task::perform(async move { engine.invite_preview(&link).await.map(Arc::new).map_err(|e| e.to_string()) }, move |r| Msg::Preview(id, r))
                }
                Route::Contact { link, id: user } => {
                    let id = self.push(Kind::Contact { link, id: user.clone(), name: None, safety: None, is_contact: false, busy: false, error: None });
                    let services = cx.services.cloned();
                    spawn(
                        move || {
                            let root = user.parse().ok();
                            let name = root.map(|r| engine.user_profile(r).display_name).filter(|n| !n.is_empty());
                            let safety = services.and_then(|s| dissent_app::identity::safety_number(&s, &user).ok());
                            let is_contact = engine.list_contacts().contacts.iter().any(|c| c.root_id == user);
                            (name, safety, is_contact)
                        },
                        move |(name, safety, is_contact)| Msg::ContactRead(id, name, safety, is_contact),
                    )
                }
                Route::Message(link) => Task::done(Msg::Out(Out::OpenMessage(link))),
                Route::Recovery(link) => Task::done(Msg::Out(Out::Recovery(link))),
                Route::DeviceLink(link) => Task::done(Msg::Out(Out::OpenDevices(link))),
                Route::Refused(text) => Task::done(Msg::Out(Out::Toast(text))),
                // An http link from the OS is not taken.
                Route::External { .. } => Task::done(Msg::Out(Out::Toast(dissent_ui_model::links::NOT_OPENABLE.into()))),
            },
            Msg::Preview(id, result) => {
                if let Some(Kind::Invite { preview, .. }) = self.find(id) {
                    *preview = Some(result);
                }
                Task::none()
            }
            Msg::Join => {
                let Some((id, Kind::Invite { link, preview: Some(Ok(p)), busy, error })) = self.top_kind() else { return Task::none() };
                if *busy || p.already_member || p.invite != dissent_core::InviteStatus::Live {
                    return Task::none();
                }
                *busy = true;
                *error = None;
                let link = link.clone();
                Task::perform(async move { engine.join_community(&link).await.map(|c| c.id).map_err(|e| e.to_string()) }, move |r| Msg::Joined(id, r))
            }
            Msg::Joined(id, result) => match result {
                Ok(community) => {
                    self.close(id);
                    Task::done(Msg::Out(Out::OpenServer(community)))
                }
                Err(e) => {
                    if let Some(Kind::Invite { busy, error, .. }) = self.find(id) {
                        *busy = false;
                        *error = Some(e);
                    }
                    Task::none()
                }
            },
            Msg::OpenServer => {
                let Some((id, Kind::Invite { preview: Some(Ok(p)), .. })) = self.top_kind() else { return Task::none() };
                let community = p.community.clone();
                self.close(id);
                Task::done(Msg::Out(Out::OpenServer(community)))
            }
            Msg::ContactRead(id, found, number, contact) => {
                if let Some(Kind::Contact { name, safety, is_contact, .. }) = self.find(id) {
                    *name = found;
                    *safety = number;
                    *is_contact = contact;
                }
                Task::none()
            }
            Msg::SendRequest => {
                let Some((id, Kind::Contact { link, busy, error, is_contact: false, .. })) = self.top_kind() else { return Task::none() };
                if *busy {
                    return Task::none();
                }
                *busy = true;
                *error = None;
                let link = link.clone();
                Task::perform(async move { engine.add_contact(&link).await.map(|_| ()).map_err(|e| e.to_string()) }, move |r| Msg::RequestSent(id, r))
            }
            Msg::RequestSent(id, result) => match result {
                Ok(()) => {
                    self.close(id);
                    Task::done(Msg::Out(Out::Toast("Contact request sent".into())))
                }
                Err(e) => {
                    if let Some(Kind::Contact { busy, error, .. }) = self.find(id) {
                        *busy = false;
                        *error = Some(e);
                    }
                    Task::none()
                }
            },
            Msg::MessageContact => {
                let Some((id, Kind::Contact { id: peer, name, .. })) = self.top_kind() else { return Task::none() };
                let out = Out::OpenDm { peer: peer.clone(), name: name.clone().unwrap_or_default() };
                self.close(id);
                Task::done(Msg::Out(out))
            }
            Msg::Lightbox { pictures, index } => {
                if pictures.is_empty() {
                    return Task::none();
                }
                let index = index.min(pictures.len() - 1);
                self.push(Kind::Lightbox { pictures, index, zoom: 2 });
                self.load_lightbox(cx.engine)
            }
            Msg::SavePicture => {
                let Some(Dialog { kind: Kind::Lightbox { pictures, index, .. }, .. }) = self.stack.last() else { return Task::none() };
                let picture = pictures[*index].clone();
                let pick = (self.picker)(Pick::Save { title: "Save picture".into(), name: picture.name.clone() });
                Task::perform(
                    async move {
                        let Some(to) = pick.await.and_then(|p| p.into_iter().next()) else { return Ok(None) };
                        let bytes = dissent_app::pictures::open_picture(&engine, picture.path).await.map_err(|e| e.to_string())?.bytes;
                        let target = to.clone();
                        tokio::task::spawn_blocking(move || std::fs::write(&target, bytes)).await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())?;
                        Ok(Some(to))
                    },
                    Msg::PictureSaved,
                )
            }
            _ => Task::none(),
        }
    }

    /// Loads the lightbox's picture and its neighbours.
    fn load_lightbox(&mut self, engine: &Engine) -> Task<Msg> {
        let Some(Dialog { kind: Kind::Lightbox { pictures, index, .. }, .. }) = self.stack.last() else { return Task::none() };
        let n = pictures.len();
        let paths: Vec<PathBuf> = [*index, (*index + 1) % n, (*index + n - 1) % n].into_iter().map(|i| pictures[i].path.clone()).collect();
        Task::batch(paths.into_iter().map(|p| self.pictures.load(engine, ImageKind::Picture, p).map(Msg::Image)))
    }

    /// The top dialog alone, for tests and for an app that hosts layers itself.
    pub fn view<'a>(&'a self, _cx: &Cx<'a>) -> Element<'a, Msg> {
        match self.stack.last() {
            Some(d) => view::dialog(self, d),
            None => iced::widget::Space::new().into(),
        }
    }

    /// `base` with the open dialogs over it. `f` maps the area's messages to the app's.
    pub fn over<'a, M: Clone + 'a>(&'a self, base: impl Into<Element<'a, M>>, f: fn(Msg) -> M) -> Element<'a, M> {
        let layers = self
            .stack
            .iter()
            .map(|d| {
                let close = (!matches!(d.kind, Kind::Disclaimer { gate: true, .. })).then(|| f(Msg::Close));
                crate::ui::organisms::Layer::new(view::dialog(self, d).map(f), close)
            })
            .collect();
        crate::ui::templates::host(base, layers)
    }

    /// Esc closes the top dialog; the lightbox takes arrows and zoom keys. Only while a dialog is open.
    pub fn subscription(&self) -> Subscription<Msg> {
        if self.stack.is_empty() {
            return Subscription::none();
        }
        keyboard::listen().filter_map(|e| match e {
            keyboard::Event::KeyPressed { key, .. } => key_msg(&key),
            _ => None,
        })
    }
}

/// What a pressed key does. The lightbox ignores keys when it is not on top (update checks).
fn key_msg(key: &Key) -> Option<Msg> {
    match key {
        Key::Named(Named::Escape) => Some(Msg::Close),
        Key::Named(Named::ArrowLeft) => Some(Msg::Nav(Nav::Prev)),
        Key::Named(Named::ArrowRight) => Some(Msg::Nav(Nav::Next)),
        Key::Character(c) if c.as_str() == "+" || c.as_str() == "=" => Some(Msg::Nav(Nav::ZoomIn)),
        Key::Character(c) if c.as_str() == "-" => Some(Msg::Nav(Nav::ZoomOut)),
        Key::Character(c) if c.as_str() == "0" => Some(Msg::Nav(Nav::ZoomReset)),
        _ => None,
    }
}
