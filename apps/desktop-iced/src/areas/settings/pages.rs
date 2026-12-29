//! The smaller pages' state: Recovery (`settings/recovery-page.tsx`), Offline delivery (`settings/inbox-page.tsx`),
//! Downloads (`transfers/download-folder.tsx`, `settings/size-limits.tsx`) and Updates and About
//! (`settings/updates-page.tsx`, `settings/about-page.tsx`).

use std::path::PathBuf;
use std::str::FromStr;

use dissent_app::updates::{UpdateInfo, UpdatePolicy};
use dissent_core::{
    ContactEntry, DeviceId, GuardianView, HostNoticeView, HostedView, InboxStats, InboxView, RootId, SizeLimits, StoreStats,
    TransferSettings, MAX_HOSTED, MAX_INBOXES,
};
use dissent_ui_model::format::{self, SizeUnit};
use dissent_ui_model::settings as rules;
use iced::Task;

use super::{blocking, err, fail, out, toast, Out};
use crate::areas::Cx;

// ---- recovery ----

/// A guardian on the page: saved or just picked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Guardian {
    pub root_id: String,
    pub display_name: String,
    pub shared: usize,
}

#[derive(Default)]
pub struct Recovery {
    pub stale: bool,
    pub loaded: Option<Result<(), String>>,
    pub guardians: Vec<Guardian>,
    pub threshold: usize,
    saved: (Vec<Guardian>, usize),
    pub picker: Option<Result<Vec<Guardian>, String>>,
    pub friend_link: String,
    pub saving: bool,
}

#[derive(Clone, Debug)]
pub enum RecoveryMsg {
    Loaded(Result<GuardianView, String>),
    TogglePicker,
    Contacts(Result<Vec<Guardian>, String>),
    Pick(Guardian),
    Remove(String),
    Threshold(usize),
    Cancel,
    Save,
    Saved(Result<GuardianView, String>),
    FriendLink(String),
    OpenFriendLink,
    RecoverAccount,
}

fn guardians_of(view: &GuardianView) -> Vec<Guardian> {
    view.guardians
        .iter()
        .map(|g| Guardian { root_id: g.root_id.clone(), display_name: g.display_name.clone(), shared: g.shared_servers.len() })
        .collect()
}

fn people(list: Vec<ContactEntry>) -> Vec<Guardian> {
    list.into_iter().map(|c| Guardian { shared: c.shared_servers.len(), root_id: c.root_id, display_name: c.display_name }).collect()
}

impl Recovery {
    pub fn load(&mut self, cx: &Cx) -> Task<super::Msg> {
        self.stale = false;
        let engine = cx.engine.clone();
        blocking(move || engine.guardians().map_err(|e| format!("Could not load guardians: {e}")), |r| super::Msg::Recovery(RecoveryMsg::Loaded(r)))
    }

    /// Contacts not yet guardians.
    pub fn free(&self) -> Vec<&Guardian> {
        match &self.picker {
            Some(Ok(list)) => list.iter().filter(|c| !self.guardians.iter().any(|g| g.root_id == c.root_id)).collect(),
            _ => Vec::new(),
        }
    }

    pub fn savable(&self) -> bool {
        !self.saving && rules::guardians_savable(self.guardians.len(), self.threshold)
    }

    pub fn update(&mut self, msg: RecoveryMsg, cx: &Cx) -> Task<super::Msg> {
        match msg {
            RecoveryMsg::Loaded(r) => {
                match r {
                    Ok(view) => {
                        // Edits in progress survive a reread caused by a contact change.
                        if self.loaded.is_none() || (&self.guardians, self.threshold) == (&self.saved.0, self.saved.1) {
                            self.guardians = guardians_of(&view);
                            self.threshold = usize::from(view.threshold).max(1);
                        }
                        self.saved = (guardians_of(&view), usize::from(view.threshold).max(1));
                        self.loaded = Some(Ok(()));
                    }
                    Err(e) => self.loaded = Some(Err(e)),
                }
                Task::none()
            }
            RecoveryMsg::TogglePicker => {
                if self.picker.take().is_some() {
                    return Task::none();
                }
                self.picker = Some(Ok(Vec::new()));
                let engine = cx.engine.clone();
                blocking(move || Ok(people(engine.list_contacts().contacts)), |r| super::Msg::Recovery(RecoveryMsg::Contacts(r)))
            }
            RecoveryMsg::Contacts(r) => {
                if self.picker.is_some() {
                    self.picker = Some(r.map_err(|e| format!("Could not load contacts: {e}")));
                }
                Task::none()
            }
            RecoveryMsg::Pick(g) => {
                if self.guardians.len() >= rules::MAX_GUARDIANS {
                    return fail(format!("You can have up to {} guardians", rules::MAX_GUARDIANS));
                }
                self.guardians.push(g);
                self.picker = None;
                Task::none()
            }
            RecoveryMsg::Remove(id) => {
                self.guardians.retain(|g| g.root_id != id);
                self.threshold = rules::threshold_after_remove(self.threshold, self.guardians.len());
                Task::none()
            }
            RecoveryMsg::Threshold(n) => {
                self.threshold = n;
                Task::none()
            }
            RecoveryMsg::Cancel => {
                (self.guardians, self.threshold) = self.saved.clone();
                self.picker = None;
                Task::done(super::Msg::Close)
            }
            RecoveryMsg::Save => {
                if !self.savable() {
                    return Task::none();
                }
                let ids: Result<Vec<RootId>, _> = self.guardians.iter().map(|g| RootId::from_str(&g.root_id)).collect();
                let Ok(ids) = ids else { return fail("A guardian's address is not valid.") };
                let threshold = u8::try_from(self.threshold).unwrap_or(u8::MAX);
                self.saving = true;
                let engine = cx.engine.clone();
                Task::perform(async move { engine.set_guardians(ids, threshold).await.map_err(err) }, |r| super::Msg::Recovery(RecoveryMsg::Saved(r)))
            }
            RecoveryMsg::Saved(r) => {
                self.saving = false;
                match r {
                    Ok(view) => {
                        self.guardians = guardians_of(&view);
                        self.threshold = usize::from(view.threshold).max(1);
                        self.saved = (self.guardians.clone(), self.threshold);
                        toast("Guardians saved")
                    }
                    Err(e) => fail(e),
                }
            }
            RecoveryMsg::FriendLink(l) => {
                self.friend_link = l;
                Task::none()
            }
            RecoveryMsg::OpenFriendLink => {
                let link = self.friend_link.trim().to_string();
                if link.is_empty() {
                    Task::none()
                } else {
                    out(Out::OpenRecoveryLink(link))
                }
            }
            RecoveryMsg::RecoverAccount => out(Out::RecoverAccount),
        }
    }
}

// ---- offline delivery ----

/// What this device holds for others, and its notices (`inbox_settings` in the Tauri app).
#[derive(Clone, Debug)]
pub struct InboxHost {
    pub stats: InboxStats,
    pub hosted: Vec<HostedView>,
    pub notices: Vec<HostNoticeView>,
    /// Contacts, root id and name.
    pub people: Vec<(String, String)>,
}

#[derive(Default)]
pub struct Inbox {
    pub stale: bool,
    pub chosen: Option<Vec<InboxView>>,
    pub host: Option<InboxHost>,
    pub offers: Option<Vec<InboxView>>,
    pub finding: bool,
    pub manual: String,
}

#[derive(Clone, Debug)]
pub enum InboxMsg {
    Chosen(Vec<InboxView>),
    Host(InboxHost),
    CheckAgain,
    Find,
    Offers(Vec<InboxView>),
    Add(String),
    Remove(String),
    Saved(Result<Vec<String>, String>),
    Manual(String),
    AddManual,
    ServeOwn(bool),
    HostFor(String, bool),
    Done(Result<(), String>),
}

fn im(msg: InboxMsg) -> super::Msg {
    super::Msg::Inbox(msg)
}

/// The owner a row names.
pub fn inbox_owner(v: &InboxView) -> &str {
    if v.own_device {
        "Your device"
    } else {
        &v.name
    }
}

/// The row's second line.
pub fn inbox_line(v: &InboxView) -> String {
    let line = rules::InboxLine {
        reachable: v.reachable,
        serving: v.serving,
        own_device: v.own_device,
        envelopes: u64::from(v.envelopes),
        key_packages: u64::from(v.key_packages),
    };
    rules::inbox_status_line(line, &format::format_size(Some(v.bytes)))
}

impl Inbox {
    pub fn load(&mut self, cx: &Cx) -> Task<super::Msg> {
        self.stale = false;
        let a = cx.engine.clone();
        let b = cx.engine.clone();
        Task::batch([
            Task::perform(async move { a.inbox_status().await }, |v| im(InboxMsg::Chosen(v))),
            blocking(
                move || {
                    Ok(InboxHost {
                        stats: b.inbox_stats(),
                        hosted: b.hosted_inboxes(),
                        notices: b.inbox_notices(),
                        people: b.list_contacts().contacts.into_iter().map(|c| (c.root_id, c.display_name)).collect(),
                    })
                },
                |r: Result<InboxHost, String>| match r {
                    Ok(h) => im(InboxMsg::Host(h)),
                    Err(e) => super::Msg::Out(Out::Error(e)),
                },
            ),
        ])
    }

    pub fn ids(&self) -> Vec<String> {
        self.chosen.iter().flatten().map(|v| v.device.clone()).collect()
    }

    pub fn full(&self) -> bool {
        self.ids().len() >= MAX_INBOXES
    }

    fn save(&self, ids: Vec<String>, cx: &Cx) -> Task<super::Msg> {
        let parsed: Result<Vec<DeviceId>, _> = ids.iter().map(|d| DeviceId::from_str(d)).collect();
        let Ok(devices) = parsed else { return fail("That is not a device id.") };
        let engine = cx.engine.clone();
        Task::perform(async move { engine.set_inboxes(devices).await.map(|()| ids).map_err(err) }, |r| im(InboxMsg::Saved(r)))
    }

    pub fn update(&mut self, msg: InboxMsg, cx: &Cx) -> Task<super::Msg> {
        match msg {
            InboxMsg::Chosen(v) => {
                self.chosen = Some(v);
                Task::none()
            }
            InboxMsg::Host(h) => {
                self.host = Some(h);
                Task::none()
            }
            InboxMsg::CheckAgain => self.load(cx),
            InboxMsg::Find => {
                self.finding = true;
                let engine = cx.engine.clone();
                Task::perform(async move { engine.inbox_candidates().await }, |v| im(InboxMsg::Offers(v)))
            }
            InboxMsg::Offers(v) => {
                self.finding = false;
                self.offers = Some(v);
                Task::none()
            }
            InboxMsg::Add(device) => {
                let mut ids = self.ids();
                if ids.len() >= MAX_INBOXES || ids.contains(&device) {
                    return Task::none();
                }
                ids.push(device);
                self.save(ids, cx)
            }
            InboxMsg::Remove(device) => {
                let ids = self.ids().into_iter().filter(|d| *d != device).collect();
                self.save(ids, cx)
            }
            InboxMsg::Saved(r) => match r {
                Ok(ids) => {
                    if let Some(o) = self.offers.as_mut() {
                        o.retain(|v| !ids.contains(&v.device));
                    }
                    self.load(cx)
                }
                Err(e) => fail(e),
            },
            InboxMsg::Manual(t) => {
                self.manual = t;
                Task::none()
            }
            InboxMsg::AddManual => {
                let device = std::mem::take(&mut self.manual).trim().to_string();
                if device.is_empty() {
                    Task::none()
                } else {
                    self.update(InboxMsg::Add(device), cx)
                }
            }
            InboxMsg::ServeOwn(on) => {
                let engine = cx.engine.clone();
                blocking(move || engine.set_serve_inbox(on).map_err(err), |r| im(InboxMsg::Done(r)))
            }
            InboxMsg::HostFor(root, on) => {
                let Ok(id) = RootId::from_str(&root) else { return Task::none() };
                if on && self.host.as_ref().is_some_and(|h| h.hosted.len() >= MAX_HOSTED) {
                    return Task::none();
                }
                let engine = cx.engine.clone();
                blocking(move || engine.host_inbox_for(id, on).map_err(err), |r| im(InboxMsg::Done(r)))
            }
            InboxMsg::Done(r) => match r {
                Ok(()) => self.load(cx),
                Err(e) => fail(e),
            },
        }
    }
}

// ---- downloads ----

/// A size limit's field: the typed amount and unit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LimitField {
    pub text: String,
    pub unit: SizeUnit,
}

impl Default for LimitField {
    fn default() -> Self {
        let (text, unit) = format::split_limit(format::DEFAULT_LIMIT);
        Self { text, unit }
    }
}

impl LimitField {
    pub fn of(bytes: u64) -> Self {
        let (text, unit) = format::split_limit(bytes);
        Self { text, unit }
    }

    /// The bytes typed, or why they are not a limit.
    pub fn parsed(&self) -> Result<u64, &'static str> {
        format::parse_limit(&self.text, self.unit)
    }

    /// Whether Save is offered: a valid amount different from the saved one.
    pub fn changed(&self, saved: u64) -> bool {
        self.parsed().is_ok_and(|b| b != saved)
    }
}

#[derive(Default)]
pub struct Downloads {
    pub stale: bool,
    pub transfer: Option<TransferSettings>,
    pub limits: Option<SizeLimits>,
    pub stats: Option<StoreStats>,
    pub upload: LimitField,
    pub download: LimitField,
    pub dir_error: Option<String>,
}

#[derive(Clone, Debug)]
pub enum DownloadsMsg {
    Loaded(Result<(TransferSettings, SizeLimits), String>),
    Stats(Result<StoreStats, String>),
    ChangeDir,
    PickedDir(Option<PathBuf>),
    ResetDir,
    DirSet(Result<TransferSettings, String>),
    Text(bool, String),
    Unit(bool, SizeUnit),
    SaveLimit(bool),
    LimitsSaved(Result<SizeLimits, String>),
}

fn dm(msg: DownloadsMsg) -> super::Msg {
    super::Msg::Downloads(msg)
}

impl Downloads {
    pub fn load(&mut self, cx: &Cx) -> Task<super::Msg> {
        self.stale = false;
        let a = cx.engine.clone();
        let b = cx.engine.clone();
        Task::batch([
            blocking(move || Ok((a.transfer_settings(), a.size_limits())), |r| dm(DownloadsMsg::Loaded(r))),
            Task::perform(async move { b.store_stats().await.map_err(err) }, |r| dm(DownloadsMsg::Stats(r))),
        ])
    }

    fn set_dir(&self, dir: Option<PathBuf>, cx: &Cx) -> Task<super::Msg> {
        let engine = cx.engine.clone();
        blocking(move || engine.set_download_dir(dir).map_err(err), |r| dm(DownloadsMsg::DirSet(r)))
    }

    pub fn saved(&self, upload: bool) -> u64 {
        self.limits.map_or(format::DEFAULT_LIMIT, |l| if upload { l.max_upload } else { l.max_download })
    }

    pub fn field(&self, upload: bool) -> &LimitField {
        if upload {
            &self.upload
        } else {
            &self.download
        }
    }

    pub fn update(&mut self, msg: DownloadsMsg, cx: &Cx) -> Task<super::Msg> {
        match msg {
            DownloadsMsg::Loaded(r) => match r {
                Ok((t, l)) => {
                    self.transfer = Some(t);
                    self.limits = Some(l);
                    self.upload = LimitField::of(l.max_upload);
                    self.download = LimitField::of(l.max_download);
                    Task::none()
                }
                Err(e) => fail(e),
            },
            DownloadsMsg::Stats(r) => {
                self.stats = r.ok();
                Task::none()
            }
            DownloadsMsg::ChangeDir => Task::perform(
                async { rfd::AsyncFileDialog::new().set_title("Save downloads to").pick_folder().await.map(|f| f.path().to_path_buf()) },
                |p| dm(DownloadsMsg::PickedDir(p)),
            ),
            DownloadsMsg::PickedDir(p) => match p {
                Some(dir) => self.set_dir(Some(dir), cx),
                None => Task::none(),
            },
            DownloadsMsg::ResetDir => self.set_dir(None, cx),
            DownloadsMsg::DirSet(r) => {
                match r {
                    Ok(t) => {
                        self.dir_error = None;
                        self.transfer = Some(t);
                    }
                    Err(e) => self.dir_error = Some(e),
                }
                Task::none()
            }
            DownloadsMsg::Text(upload, t) => {
                if upload {
                    self.upload.text = t;
                } else {
                    self.download.text = t;
                }
                Task::none()
            }
            DownloadsMsg::Unit(upload, u) => {
                if upload {
                    self.upload.unit = u;
                } else {
                    self.download.unit = u;
                }
                Task::none()
            }
            DownloadsMsg::SaveLimit(upload) => {
                let (Some(mut limits), Ok(bytes)) = (self.limits, self.field(upload).parsed()) else { return Task::none() };
                if upload {
                    limits.max_upload = bytes;
                } else {
                    limits.max_download = bytes;
                }
                let engine = cx.engine.clone();
                blocking(move || engine.set_size_limits(limits).map_err(err), |r| dm(DownloadsMsg::LimitsSaved(r)))
            }
            DownloadsMsg::LimitsSaved(r) => match r {
                Ok(l) => {
                    self.limits = Some(l);
                    self.upload = LimitField::of(l.max_upload);
                    self.download = LimitField::of(l.max_download);
                    Task::none()
                }
                Err(e) => fail(e),
            },
        }
    }
}

/// The storage rows under the download folder: what the store holds, by kind.
pub fn storage_rows(s: &StoreStats) -> Vec<(&'static str, String)> {
    let size = |b: u64| format::format_size(Some(b));
    vec![
        ("Files", format!("{} · {} of {}", rules::plural(s.files, "file"), size(s.used_bytes), size(s.budget_bytes))),
        ("Shared by you", size(s.shared_bytes)),
        ("Downloaded", size(s.downloaded_bytes)),
        ("Partial downloads", size(s.partial_bytes)),
        ("Thumbnails", size(s.thumbnail_bytes)),
    ]
}

// ---- updates and about ----

#[derive(Default)]
pub struct Updates {
    pub policy: Option<UpdatePolicy>,
    pub checking: bool,
    pub status: String,
    pub found: Option<UpdateInfo>,
}

#[derive(Clone, Debug)]
pub enum UpdatesMsg {
    Policy(Option<UpdatePolicy>),
    Check,
    DoCheck,
    Checked(Result<Option<UpdateInfo>, String>),
    View,
    Link(String),
}

fn um(msg: UpdatesMsg) -> super::Msg {
    super::Msg::Updates(msg)
}

/// The question asked before a check while the IP address is hidden.
pub const CHECK_SHOWS_IP_QUESTION: &str =
    "Checking for updates connects to GitHub directly, so GitHub sees your IP address. Your relay keeps hiding it from everyone else.";

/// The licence links on the Updates page.
pub const LICENSES: [(&str, &str); 3] = [
    ("MIT", "https://opensource.org/license/mit"),
    ("Apache-2.0", "https://www.apache.org/licenses/LICENSE-2.0"),
    ("Lucide license", "https://lucide.dev/license"),
];

impl Updates {
    pub fn open(&mut self, cx: &Cx) -> Task<super::Msg> {
        match cx.services.cloned() {
            Some(s) => blocking(move || Ok(dissent_app::updates::update_policy(&s)), |r| um(UpdatesMsg::Policy(r.ok()))),
            None => Task::none(),
        }
    }

    pub fn update(&mut self, msg: UpdatesMsg, cx: &Cx) -> Task<super::Msg> {
        match msg {
            UpdatesMsg::Policy(p) => {
                self.policy = p;
                Task::none()
            }
            UpdatesMsg::Check => {
                if self.policy.as_ref().is_some_and(|p| p.hidden_ip) {
                    Task::done(super::Msg::Ask(super::Ask::CheckUpdates))
                } else {
                    self.update(UpdatesMsg::DoCheck, cx)
                }
            }
            UpdatesMsg::DoCheck => {
                self.checking = true;
                self.status = "Checking…".into();
                self.found = None;
                out(Out::CheckForUpdates)
            }
            UpdatesMsg::Checked(r) => {
                self.checking = false;
                self.status = match &r {
                    Ok(Some(info)) => format!("Update available: v{}", info.version),
                    Ok(None) => "You’re up to date.".into(),
                    Err(_) => "Couldn’t check for updates right now.".into(),
                };
                self.found = r.ok().flatten();
                self.open(cx)
            }
            UpdatesMsg::View => match self.found.clone() {
                Some(info) => out(Out::ViewUpdate(info)),
                None => Task::none(),
            },
            UpdatesMsg::Link(url) => out(Out::OpenLink(url)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_limit_field_offers_save_only_for_a_new_valid_amount() {
        let f = LimitField::of(10 * format::GB);
        assert_eq!((f.text.as_str(), f.unit), ("10", SizeUnit::Gb));
        assert!(!f.changed(10 * format::GB));
        let f = LimitField { text: "20".into(), unit: SizeUnit::Gb };
        assert!(f.changed(10 * format::GB));
        let bad = LimitField { text: "abc".into(), unit: SizeUnit::Mb };
        assert!(bad.parsed().is_err() && !bad.changed(1));
    }

    #[test]
    fn removing_a_guardian_lowers_the_threshold_to_fit() {
        let g = |id: &str| Guardian { root_id: id.into(), display_name: id.into(), shared: 0 };
        let mut r = Recovery { guardians: vec![g("a"), g("b"), g("c")], threshold: 3, ..Recovery::default() };
        assert!(r.savable());
        r.guardians.retain(|x| x.root_id != "c");
        r.threshold = rules::threshold_after_remove(r.threshold, r.guardians.len());
        assert_eq!(r.threshold, 2);
        r.picker = Some(Ok(vec![g("a"), g("d")]));
        assert_eq!(r.free().iter().map(|x| x.root_id.as_str()).collect::<Vec<_>>(), vec!["d"]);
        let empty = Recovery { threshold: 1, ..Recovery::default() };
        assert!(!empty.savable(), "no guardians, nothing to sign");
    }

    #[test]
    fn storage_rows_read_like_sizes() {
        let s = StoreStats {
            used_bytes: 2048,
            files: 1,
            budget_bytes: 4096,
            shared_bytes: 0,
            downloaded_bytes: 0,
            partial_bytes: 0,
            thumbnail_bytes: 0,
        };
        let rows = storage_rows(&s);
        assert_eq!(rows[0].0, "Files");
        assert!(rows[0].1.starts_with("1 file · "));
    }
}
