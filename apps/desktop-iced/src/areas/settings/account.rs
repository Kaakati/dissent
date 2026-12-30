//! Settings › My identity (`settings/account-page.tsx`): the avatar, decoration, banner and profile colours, the
//! display name, the user and device addresses, the website handle, and the recovery phrase (shown after a question,
//! and imported, which restarts the engine on the restored identity).
//!
//! Pictures are picked with the system file dialog and cropped to the middle at the size the engine takes
//! (`dissent_ui_model::crop`); the web UI's pan and zoom editor is not here yet.

use std::str::FromStr;
use std::sync::Arc;

use dissent_app::website_handles::{CheckView, SetupView, State as CheckState};
use dissent_app::Services;
use dissent_core::{CommunityId, CropRect, DecorationView, DeviceId, Engine, MeView, RootId};
use dissent_ui_model::crop;
use dissent_ui_model::profile_theme::{from_hex, to_hex};
use iced::widget::image::Handle;
use iced::Task;

use super::{blocking, err, fail, out, toast, Ask, Out};
use crate::areas::Cx;
use crate::store::query::Query;
use crate::ui::decorations::{self, Decorations, Motion, BUILTINS};

/// What the colour pickers start on when there are no colours yet: a dark top running into the app's accent.
pub const THEME_START: (&str, &str) = ("#1c1d33", "#d93f00");
/// The longest display name.
pub const NAME_MAX: usize = 64;

/// A decoration used before, to pick again, with this device's copy of its art.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recent {
    pub id: String,
    pub art: DecorationView,
}

impl Recent {
    /// The key its art is decoded under in [`State::decorations`].
    pub fn key(&self) -> String {
        format!("recent:{}", self.id)
    }
}

/// The key a built-in's art is decoded under in [`State::decorations`].
pub fn builtin_key(id: &str) -> String {
    format!("builtin:{id}")
}

fn recents(engine: Engine) -> Result<Vec<Recent>, String> {
    Ok(engine
        .recent_decorations()
        .into_iter()
        .map(|r| Recent { id: r.id, art: DecorationView { builtin: None, decoration_image: Some(r.decoration_image), decoration_poster: r.decoration_poster } })
        .collect())
}

#[derive(Default)]
pub struct State {
    pub me: Query<MeView>,
    pub avatar: Option<Handle>,
    pub banner: Option<Handle>,
    shown_avatar: Option<String>,
    shown_banner: Option<String>,
    pub name: String,
    pub name_edited: bool,
    pub theme: (String, String),
    pub theme_edited: bool,
    pub recents: Vec<Recent>,
    /// The picker's art: your decoration (looping, for the preview, under your root id), the built-ins' and the recent
    /// uploads' stills (under [`builtin_key`] and [`Recent::key`]).
    pub decorations: Decorations,
    pub handle: Option<SetupView>,
    pub domain: String,
    pub checking: bool,
    pub claiming: bool,
    pub phrase: Option<String>,
    pub import: String,
    /// How many servers this person is in, for "Use as my handle in my servers".
    pub servers: usize,
    pub busy: bool,
    /// The user address as a QR code, encoded when the address changes.
    pub user_qr: crate::ui::Qr,
}

#[derive(Clone, Debug)]
pub enum Msg {
    MeLoaded(u64, Box<MeView>),
    MeFailed(u64, String),
    Picture { banner: bool, path: String, result: Result<Handle, String> },
    Recents(Vec<Recent>),
    Decoration(decorations::Loaded),
    Servers(usize),
    Name(String),
    SaveName,
    PickAvatar,
    DoClearAvatar,
    PickBanner,
    BannerPreset(u8),
    ClearBanner,
    ThemePrimary(String),
    ThemeAccent(String),
    SaveTheme,
    ResetTheme,
    PickDecoration,
    UseRecent(String),
    UseBuiltin(String),
    ClearDecoration,
    /// A profile write finished: the toast for success, or the error.
    Saved(Result<Option<&'static str>, String>),
    Setup(Result<SetupView, String>),
    Domain(String),
    SetDomain,
    Check,
    Checked(Result<CheckView, String>),
    DoRemoveHandle,
    ClaimEverywhere(String),
    Claimed { handle: String, claimed: usize, servers: usize },
    TogglePhrase,
    RevealPhrase,
    Phrase(Result<String, String>),
    CopyPhrase,
    ImportText(String),
    Import,
    DoImport(String),
    Imported(Result<super::Fresh, String>),
    Copy { what: &'static str, value: String },
}

fn m(msg: Msg) -> super::Msg {
    super::Msg::Account(msg)
}

/// The full address of a base32 id, or empty when it does not parse.
pub fn user_address(root_id: &str) -> String {
    RootId::from_str(root_id).map(|r| r.address()).unwrap_or_default()
}

pub fn device_address(device_id: &str) -> String {
    DeviceId::from_str(device_id).map(|d| d.address()).unwrap_or_default()
}

/// The display name to save, or why not.
pub fn checked_name(typed: &str) -> Result<String, &'static str> {
    let name = typed.trim();
    if name.is_empty() {
        Err("Display name cannot be empty")
    } else {
        Ok(name.chars().take(NAME_MAX).collect())
    }
}

/// The two colours of the theme draft, when both are valid `#rrggbb`.
pub fn theme_of(draft: &(String, String)) -> Option<([u8; 3], [u8; 3])> {
    Some((from_hex(&draft.0)?, from_hex(&draft.1)?))
}

/// Whether the draft differs from what is saved.
pub fn theme_changed(draft: &(String, String), saved: Option<([u8; 3], [u8; 3])>) -> bool {
    match saved {
        Some((p, a)) => draft.0 != to_hex(p) || draft.1 != to_hex(a),
        None => true,
    }
}

/// `bytes` as a picture of `w` x `h` (the middle of it, cropped to that shape), PNG, under `max_bytes`: smaller
/// sizes are tried until one fits.
pub fn fit_picture(bytes: &[u8], w: u32, h: u32, max_bytes: usize) -> Result<Vec<u8>, String> {
    let img = image::load_from_memory(bytes).map_err(|_| "That file is not a picture Dissent can read.".to_string())?;
    let r = crop::centred(img.width(), img.height(), w, h);
    let cropped = img.crop_imm(r.x, r.y, r.w, r.h);
    for (tw, th) in crop::sizes(w, h) {
        let (tw, th) = (tw.min(r.w).max(1), th.min(r.h).max(1));
        let scaled = cropped.resize_exact(tw, th, image::imageops::FilterType::Lanczos3);
        let mut out = std::io::Cursor::new(Vec::new());
        scaled.write_to(&mut out, image::ImageFormat::Png).map_err(err)?;
        let out = out.into_inner();
        if out.len() <= max_bytes {
            return Ok(out);
        }
    }
    Err(format!("That picture is too detailed to fit in {} KB.", max_bytes / 1024))
}

fn is_gif(bytes: &[u8]) -> bool {
    bytes.starts_with(b"GIF8")
}

/// Asks for a picture file; `None` when the dialog was cancelled.
async fn pick_file(title: &str, exts: &[&str]) -> Option<Vec<u8>> {
    let file = rfd::AsyncFileDialog::new().set_title(title).add_filter("Pictures", exts).pick_file().await?;
    Some(file.read().await)
}

impl State {
    pub fn open(&mut self, cx: &Cx) -> Task<super::Msg> {
        self.me.invalidate();
        let mut tasks = vec![self.flush(cx)];
        let engine = cx.engine.clone();
        tasks.push(blocking(move || recents(engine), |r| m(Msg::Recents(r.unwrap_or_default()))));
        let engine = cx.engine.clone();
        tasks.push(blocking(move || Ok(engine.communities().len()), |r| m(Msg::Servers(r.unwrap_or_default()))));
        if let Some(s) = cx.services.cloned() {
            tasks.push(blocking(move || dissent_app::website_handles::setup(&s).map_err(err), |r| m(Msg::Setup(r))));
        }
        Task::batch(tasks)
    }

    pub fn flush(&mut self, cx: &Cx) -> Task<super::Msg> {
        if !self.me.needs_fetch() {
            return Task::none();
        }
        crate::store::fetch(
            &mut self.me,
            cx.engine,
            |e| Ok(e.me()),
            |g, v| m(Msg::MeLoaded(g, Box::new(v))),
            |g, e| m(Msg::MeFailed(g, e)),
        )
    }

    fn load_picture(&mut self, engine: &Engine, banner: bool, path: Option<String>) -> Task<super::Msg> {
        let shown = if banner { &mut self.shown_banner } else { &mut self.shown_avatar };
        if *shown == path {
            return Task::none();
        }
        shown.clone_from(&path);
        let Some(path) = path else {
            if banner {
                self.banner = None;
            } else {
                self.avatar = None;
            }
            return Task::none();
        };
        let engine = engine.clone();
        let side = if banner { 960 } else { 160 };
        let p = path.clone();
        Task::perform(
            async move {
                let picture = dissent_app::pictures::open_picture(&engine, p).await.map_err(err)?;
                tokio::task::spawn_blocking(move || crate::ui::images::decode(&picture.bytes, side)).await.map_err(err)?.map(|d| d.handle)
            },
            move |result| m(Msg::Picture { banner, path, result }),
        )
    }

    /// Runs a profile write off the UI thread; the profile is read again after it.
    fn write<F>(&mut self, engine: &Engine, done: Option<&'static str>, f: impl FnOnce(Engine) -> F + Send + 'static) -> Task<super::Msg>
    where
        F: std::future::Future<Output = Result<(), String>> + Send + 'static,
    {
        self.busy = true;
        let engine = engine.clone();
        Task::perform(async move { f(engine).await.map(|()| done) }, |r| m(Msg::Saved(r)))
    }

    pub fn update(&mut self, msg: Msg, cx: &Cx) -> Task<super::Msg> {
        match msg {
            Msg::MeLoaded(g, me) => {
                if !self.me.finish(g, *me) {
                    return Task::none();
                }
                let me = self.me.value().cloned().expect("just stored");
                self.user_qr.set(&user_address(&me.root_id));
                if !self.name_edited {
                    self.name = me.display_name.clone();
                }
                if !self.theme_edited {
                    self.theme = match &me.theme {
                        Some(t) => (to_hex(t.primary), to_hex(t.accent)),
                        None => (THEME_START.0.to_string(), THEME_START.1.to_string()),
                    };
                }
                let banner = me.banner_poster.clone().or(me.banner.clone());
                self.decorations.wear(&me.root_id, me.decoration.as_ref());
                let worn = [Motion::Moving, Motion::Still].map(|motion| self.decorations.load(cx.engine, &me.root_id, motion).map(|l| m(Msg::Decoration(l))));
                Task::batch([self.load_picture(cx.engine, false, me.avatar.clone()), self.load_picture(cx.engine, true, banner), Task::batch(worn)])
            }
            Msg::MeFailed(g, e) => {
                self.me.fail(g);
                tracing::debug!(error = %e, "profile read failed");
                Task::none()
            }
            Msg::Picture { banner, path, result } => {
                let shown = if banner { &self.shown_banner } else { &self.shown_avatar };
                if shown.as_deref() == Some(path.as_str()) {
                    let handle = result.ok();
                    if banner {
                        self.banner = handle;
                    } else {
                        self.avatar = handle;
                    }
                }
                Task::none()
            }
            Msg::Recents(r) => {
                self.recents = r;
                let mut tiles: Vec<(String, DecorationView)> = BUILTINS
                    .iter()
                    .map(|b| (builtin_key(b.id), DecorationView { builtin: Some(b.id.to_string()), decoration_image: None, decoration_poster: None }))
                    .collect();
                tiles.extend(self.recents.iter().map(|r| (r.key(), r.art.clone())));
                let tasks: Vec<_> = tiles
                    .iter()
                    .map(|(key, art)| {
                        self.decorations.wear(key, Some(art));
                        self.decorations.load(cx.engine, key, Motion::Still).map(|l| m(Msg::Decoration(l)))
                    })
                    .collect();
                Task::batch(tasks)
            }
            Msg::Decoration(loaded) => {
                self.decorations.on_loaded(loaded);
                Task::none()
            }
            Msg::Servers(n) => {
                self.servers = n;
                Task::none()
            }
            Msg::Name(n) => {
                self.name = n;
                self.name_edited = true;
                Task::none()
            }
            Msg::SaveName => match checked_name(&self.name) {
                Err(e) => fail(e),
                Ok(name) => {
                    self.name_edited = false;
                    self.write(cx.engine, Some("Display name saved"), move |e| async move { e.set_display_name(name).await.map_err(err) })
                }
            },
            Msg::PickAvatar => {
                let engine = cx.engine.clone();
                self.busy = true;
                Task::perform(
                    async move {
                        let Some(bytes) = pick_file("Choose an avatar", &["png", "jpg", "jpeg", "webp", "gif"]).await else { return Ok(None) };
                        let png = tokio::task::spawn_blocking(move || fit_picture(&bytes, crop::AVATAR_SIDE, crop::AVATAR_SIDE, crop::AVATAR_MAX_BYTES))
                            .await
                            .map_err(err)??;
                        engine.set_avatar(png).await.map_err(err)?;
                        Ok(None)
                    },
                    |r| m(Msg::Saved(r)),
                )
            }
            Msg::DoClearAvatar => self.write(cx.engine, None, |e| async move { e.clear_avatar().await.map_err(err) }),
            Msg::PickBanner => {
                let engine = cx.engine.clone();
                self.busy = true;
                Task::perform(
                    async move {
                        let Some(bytes) = pick_file("Choose a banner", &["png", "jpg", "jpeg", "webp", "gif"]).await else { return Ok(None) };
                        if is_gif(&bytes) {
                            if bytes.len() > crop::ANIMATED_BANNER_MAX_BYTES {
                                return Err("A GIF banner can be up to 2 MB.".into());
                            }
                            let (w, h) = image::load_from_memory(&bytes).map(|i| (i.width(), i.height())).map_err(err)?;
                            let r = crop::centred(w, h, 16, 9);
                            let encoded = engine.prepare_animated_banner(bytes, CropRect { x: r.x, y: r.y, w: r.w, h: r.h, rot: 0 }).await.map_err(err)?;
                            engine.set_profile_banner_animated(encoded.gif, encoded.poster).await.map_err(err)?;
                        } else {
                            let png = tokio::task::spawn_blocking(move || fit_picture(&bytes, crop::BANNER_W, crop::BANNER_H, crop::BANNER_MAX_BYTES))
                                .await
                                .map_err(err)??;
                            engine.set_profile_banner(png).await.map_err(err)?;
                        }
                        Ok(None)
                    },
                    |r| m(Msg::Saved(r)),
                )
            }
            Msg::BannerPreset(p) => self.write(cx.engine, None, move |e| async move { e.set_profile_banner_preset(p).await.map_err(err) }),
            Msg::ClearBanner => self.write(cx.engine, None, |e| async move { e.clear_profile_banner().await.map_err(err) }),
            Msg::ThemePrimary(c) => {
                self.theme.0 = c;
                self.theme_edited = true;
                Task::none()
            }
            Msg::ThemeAccent(c) => {
                self.theme.1 = c;
                self.theme_edited = true;
                Task::none()
            }
            Msg::SaveTheme => match theme_of(&self.theme) {
                None => fail("Enter each colour as #rrggbb."),
                Some((p, a)) => {
                    self.theme_edited = false;
                    self.write(cx.engine, None, move |e| async move { e.set_profile_theme(p, a).await.map_err(err) })
                }
            },
            Msg::ResetTheme => {
                self.theme = (THEME_START.0.to_string(), THEME_START.1.to_string());
                self.theme_edited = false;
                self.write(cx.engine, None, |e| async move { e.clear_profile_theme().await.map_err(err) })
            }
            Msg::PickDecoration => {
                let engine = cx.engine.clone();
                self.busy = true;
                Task::perform(
                    async move {
                        let Some(bytes) = pick_file("Choose a decoration", &["png", "gif", "webp"]).await else { return Ok(None) };
                        if bytes.len() > crop::DECORATION_MAX_BYTES {
                            return Err("A decoration can be up to 2 MB.".into());
                        }
                        engine.set_avatar_decoration(bytes).await.map_err(err)?;
                        Ok(None)
                    },
                    |r| m(Msg::Saved(r)),
                )
            }
            Msg::UseRecent(id) => self.write(cx.engine, None, move |e| async move { e.set_avatar_decoration_recent(id).await.map_err(err) }),
            Msg::UseBuiltin(id) => self.write(cx.engine, None, move |e| async move { e.set_avatar_decoration_builtin(id).await.map_err(err) }),
            Msg::ClearDecoration => self.write(cx.engine, None, |e| async move { e.clear_avatar_decoration().await.map_err(err) }),
            Msg::Saved(r) => {
                self.busy = false;
                self.me.invalidate();
                let engine = cx.engine.clone();
                let recents = blocking(move || recents(engine), |r| m(Msg::Recents(r.unwrap_or_default())));
                let note = match r {
                    Ok(Some(t)) => toast(t),
                    Ok(None) => Task::none(),
                    Err(e) => fail(e),
                };
                Task::batch([self.flush(cx), recents, note, out(Out::MeChanged)])
            }
            Msg::Setup(r) => match r {
                Ok(s) => {
                    self.handle = Some(s);
                    self.domain.clear();
                    Task::none()
                }
                Err(e) => fail(e),
            },
            Msg::Domain(d) => {
                self.domain = d;
                Task::none()
            }
            Msg::SetDomain => {
                let domain = self.domain.trim().to_string();
                match (domain.is_empty(), cx.services.cloned()) {
                    (false, Some(s)) => blocking(move || dissent_app::website_handles::set_domain(&s, &domain).map_err(err), |r| m(Msg::Setup(r))),
                    _ => Task::none(),
                }
            }
            Msg::Check => {
                let Some(s) = cx.services.cloned() else { return Task::none() };
                self.checking = true;
                Task::perform(async move { dissent_app::website_handles::check_own(&s).await.map_err(err) }, |r| m(Msg::Checked(r)))
            }
            Msg::Checked(r) => {
                self.checking = false;
                match r {
                    Ok(check) => {
                        if let Some(h) = self.handle.as_mut() {
                            h.check = Some(check);
                        }
                        Task::none()
                    }
                    Err(e) => fail(e),
                }
            }
            Msg::DoRemoveHandle => match cx.services.cloned() {
                Some(s) => blocking(move || dissent_app::website_handles::remove_domain(&s).map_err(err), |r| m(Msg::Setup(r))),
                None => Task::none(),
            },
            Msg::ClaimEverywhere(handle) => {
                self.claiming = true;
                let engine = cx.engine.clone();
                Task::perform(
                    async move {
                        let communities = engine.communities();
                        let mut claimed = 0;
                        for c in &communities {
                            let Ok(id) = CommunityId::from_str(&c.id) else { continue };
                            // Taken or refused in that server: the count says so.
                            if engine.claim_handle(id, handle.clone()).await.is_ok() {
                                claimed += 1;
                            }
                        }
                        (handle, claimed, communities.len())
                    },
                    |(handle, claimed, servers)| m(Msg::Claimed { handle, claimed, servers }),
                )
            }
            Msg::Claimed { handle, claimed, servers } => {
                self.claiming = false;
                let text = claim_text(&handle, claimed, servers);
                if claimed > 0 {
                    toast(text)
                } else {
                    fail(text)
                }
            }
            Msg::TogglePhrase => {
                if self.phrase.take().is_some() {
                    Task::none()
                } else {
                    Task::done(super::Msg::Ask(Ask::ShowPhrase))
                }
            }
            Msg::RevealPhrase => match cx.services.cloned() {
                Some(s) => blocking(move || dissent_app::identity::export_phrase(&s).map_err(err), |r| m(Msg::Phrase(r))),
                None => Task::none(),
            },
            Msg::Phrase(r) => match r {
                Ok(p) => {
                    self.phrase = Some(p);
                    Task::none()
                }
                Err(e) => fail(e),
            },
            Msg::CopyPhrase => {
                let (Some(p), Some(s)) = (self.phrase.clone(), cx.services.cloned()) else { return Task::none() };
                Task::perform(
                    async move { s.clipboard().copy_secret_for(p, dissent_app::secret_clipboard::CLEAR_AFTER).map(|_| ()).map_err(err) },
                    |r| match r {
                        Ok(()) => m(Msg::Saved(Ok(Some("Recovery phrase copied. The clipboard clears in a minute.")))),
                        Err(e) => super::Msg::Out(Out::Error(e)),
                    },
                )
            }
            Msg::ImportText(t) => {
                self.import = t;
                Task::none()
            }
            Msg::Import => {
                let words = self.import.trim().to_string();
                if words.is_empty() {
                    Task::none()
                } else {
                    Task::done(super::Msg::Ask(Ask::ImportPhrase(words)))
                }
            }
            Msg::DoImport(words) => {
                let Some(s) = cx.services.cloned() else { return Task::none() };
                self.busy = true;
                import(s, words)
            }
            Msg::Imported(r) => {
                self.busy = false;
                match r {
                    Ok(super::Fresh(engine)) => {
                        self.import.clear();
                        self.phrase = None;
                        Task::batch([toast("Identity restored"), out(Out::Restarted(engine))])
                    }
                    Err(e) => fail(e),
                }
            }
            Msg::Copy { what, value } => Task::batch([iced::clipboard::write(value), toast(format!("{what} copied"))]),
        }
    }

    /// Whether the last check of the own handle passed.
    pub fn verified(&self) -> bool {
        self.handle.as_ref().and_then(|h| h.check.as_ref()).is_some_and(|c| c.state == CheckState::Verified)
    }
}

fn import(services: Arc<Services>, words: String) -> Task<super::Msg> {
    Task::perform(async move { dissent_app::identity::import_phrase(&services, &words).await.map(super::Fresh).map_err(err) }, |r| m(Msg::Imported(r)))
}

/// The toast after claiming a website handle in every server.
pub fn claim_text(handle: &str, claimed: usize, servers: usize) -> String {
    format!("@{handle} is your handle in {claimed} of {servers} server{}", if servers == 1 { "" } else { "s" })
}

/// The line under the website handle's record: verified, why not, or not checked yet.
pub fn check_line(check: Option<&CheckView>) -> String {
    match check {
        Some(c) if c.state == CheckState::Verified => {
            "Verified. People who share a server with you see the mark once their app checks it too.".into()
        }
        Some(c) if c.state == CheckState::Failed => format!("Not verified. {}", c.reason.as_deref().unwrap_or_default()).trim_end().to_string(),
        Some(CheckView { reason: Some(r), .. }) => format!("Not checked yet. {r}"),
        _ => "Not checked yet.".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_trimmed_and_must_not_be_empty() {
        assert_eq!(checked_name("  Ada  "), Ok("Ada".into()));
        assert_eq!(checked_name("   "), Err("Display name cannot be empty"));
        assert_eq!(checked_name(&"x".repeat(80)).unwrap().len(), NAME_MAX);
    }

    #[test]
    fn the_theme_draft_needs_two_colours_and_a_change() {
        let draft = ("#1c1d33".to_string(), "#d93f00".to_string());
        assert_eq!(theme_of(&draft), Some(([0x1c, 0x1d, 0x33], [0xd9, 0x3f, 0x00])));
        assert_eq!(theme_of(&("#zz".into(), "#d93f00".into())), None);
        let saved = ([0x1c, 0x1d, 0x33], [0xd9, 0x3f, 0x00]);
        assert!(!theme_changed(&draft, Some(saved)));
        assert!(theme_changed(&("#000000".into(), "#d93f00".into()), Some(saved)));
        assert!(theme_changed(&draft, None));
    }

    #[test]
    fn a_picture_is_cropped_to_its_shape_and_fits_its_limit() {
        let img = image::DynamicImage::new_rgb8(600, 300);
        let mut bytes = std::io::Cursor::new(Vec::new());
        img.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        let out = fit_picture(bytes.get_ref(), crop::AVATAR_SIDE, crop::AVATAR_SIDE, crop::AVATAR_MAX_BYTES).unwrap();
        let back = image::load_from_memory(&out).unwrap();
        assert_eq!((back.width(), back.height()), (256, 256));
        assert!(out.len() <= crop::AVATAR_MAX_BYTES);
        assert!(fit_picture(b"not a picture", 1, 1, 10).is_err());
    }

    #[test]
    fn addresses_and_texts() {
        let root = dissent_core::Identity::create(1).root_id();
        assert!(user_address(&root.to_string()).starts_with("dsu1"));
        assert_eq!(user_address("nope"), "");
        assert_eq!(claim_text("example.com", 1, 2), "@example.com is your handle in 1 of 2 servers");
        assert_eq!(claim_text("example.com", 0, 1), "@example.com is your handle in 0 of 1 server");
        assert_eq!(check_line(None), "Not checked yet.");
    }
}
