//! Adding to a server's file tracker from the Files page: the new-category dialog (`CategoryEditor` in
//! `server-settings/files-section.tsx`), Add files (`add-files-dialog.tsx`) and Add folder (`add-folder-dialog.tsx`).
//!
//! The picker hands paths to the engine as chosen (`allow_paths`). Each file is then checked against the target
//! category (`prepare_listing`), which also makes it listable, before `list_files` or `list_folder` publishes it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use dissent_core::tracker::adding::PickedView;
use dissent_core::tracker::catalog::{AddItem, AddSpecView, CandidateView, CategoryInput, FilesView, ReaderSpecView};
use dissent_core::tracker::folders::FolderScan;
use dissent_core::tracker::{CategoryId, DownloadRules, SeedLimit};
use dissent_core::{CommunityId, Engine};
use dissent_ui_model::format::format_bytes;
use iced::widget::{button, checkbox, column, container, pick_list, radio, row, text, text_input};
use iced::{Alignment, Background, Border, Element, Length, Task, Theme};

use super::os::Pick;
use super::tracker::Change;
use super::{Out, Page, State};
use crate::ui::modal::{self, Layer};
use crate::ui::style::button::Button as Kind;
use crate::ui::{fonts, style, tokens, Palette};

/// Who may add files to a new category (`WHO` in `files-section.tsx`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Who(pub &'static str, pub &'static str);

pub const WHO: [Who; 5] = [
    Who("member", "Every member"),
    Who("moderator", "Moderators+"),
    Who("admin", "Owner, admins"),
    Who("owner", "Owner only"),
    Who("none", "Only listed roles, members or levels"),
];

impl std::fmt::Display for Who {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.1)
    }
}

/// A category to pick in the add dialogs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub id: String,
    pub name: String,
}

impl std::fmt::Display for Target {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.name)
    }
}

/// The new-category form.
#[derive(Clone, Debug)]
pub struct CategoryDraft {
    pub name: String,
    pub types: BTreeSet<String>,
    pub tags: String,
    pub who: Who,
    pub ratio_on: bool,
    pub ratio: String,
    pub after_gb: String,
    pub seed_on: bool,
    pub hours: String,
    /// "Only some members": the category is sealed under its own key for `picked` (and the owner and admins).
    pub restricted: bool,
    pub picked: BTreeSet<String>,
    /// The server's members who could be picked, as (root id, name): not banned, not seeders.
    pub members: Vec<(String, String)>,
}

impl Default for CategoryDraft {
    fn default() -> Self {
        Self {
            name: String::new(),
            types: BTreeSet::new(),
            tags: String::new(),
            who: WHO[2],
            ratio_on: false,
            ratio: "0.5".into(),
            after_gb: "0".into(),
            seed_on: false,
            hours: "24".into(),
            restricted: false,
            picked: BTreeSet::new(),
            members: Vec::new(),
        }
    }
}

const GB: u64 = 1_000_000_000;

/// Tags as typed: `#a #b, c` is `[a, b, c]`.
pub fn tags_of(typed: &str) -> Vec<String> {
    typed.split(|c: char| c.is_whitespace() || c == ',').map(|t| t.trim_start_matches('#')).filter(|t| !t.is_empty()).map(str::to_owned).collect()
}

impl CategoryDraft {
    /// What the engine takes, or why the form is not ready.
    pub fn input(&self) -> Result<CategoryInput, String> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err("Give the category a name.".into());
        }
        let ratio = if self.ratio_on {
            let r: f64 = self.ratio.trim().parse().map_err(|_| "The ratio is a number such as 0.5.".to_string())?;
            Some((r.max(0.0) * 1000.0).round() as u32)
        } else {
            None
        };
        let after: u64 = if self.ratio_on { self.after_gb.trim().parse().map_err(|_| "The gigabytes are a whole number.".to_string())? } else { 0 };
        let hours = if self.seed_on { Some(self.hours.trim().parse::<u32>().map_err(|_| "The hours are a whole number.".to_string())?.max(1)) } else { None };
        Ok(CategoryInput {
            name: name.chars().take(48).collect(),
            icon: "folder".into(),
            types: self.types.iter().cloned().collect(),
            default_tags: tags_of(&self.tags),
            rules: DownloadRules { min_ratio_milli: ratio, ratio_after_bytes: after.saturating_mul(GB), seed_hours: hours },
            add: AddSpecView { min_rank: self.who.0.into(), roles: Vec::new(), members: Vec::new(), min_level: 0 },
            // `{ min_rank: 'admin', roles: [], members }` as the web editor sends it: owner and admins always see it.
            visible: self.restricted.then(|| ReaderSpecView { min_rank: "admin".into(), roles: Vec::new(), members: self.picked.iter().cloned().collect() }),
        })
    }
}

/// Add files: what was picked, and what checking it against the category found.
#[derive(Clone, Debug)]
pub struct AddFiles {
    pub found: Vec<PickedView>,
    pub on: BTreeSet<String>,
    pub checked: BTreeMap<String, CandidateView>,
    pub category: String,
    pub tags: String,
    pub description: String,
    pub keep_seeding: bool,
    /// Which check the results are for: a category change starts another.
    pub check: u64,
}

/// Add folder: what the folder holds, and what checking its files found.
#[derive(Clone, Debug)]
pub struct AddFolder {
    pub scan: Option<FolderScan>,
    pub on: BTreeSet<String>,
    pub checked: BTreeMap<String, CandidateView>,
    pub category: String,
    pub tag: String,
    pub separate: bool,
    pub check: u64,
    pub folder: PathBuf,
}

#[derive(Clone, Debug)]
pub enum Form {
    Category(CategoryDraft),
    Files(AddFiles),
    Folder(AddFolder),
}

/// An open add dialog.
#[derive(Clone, Debug)]
pub struct Adding {
    pub community: String,
    /// The dialog's title: "Add files to Releases", "Add folder photos".
    pub title: String,
    pub form: Form,
    pub busy: bool,
    pub error: Option<String>,
}

#[derive(Clone, Debug)]
pub enum Msg {
    NewCategory,
    Name(String),
    ToggleType(String),
    Tags(String),
    Who(Who),
    RatioOn(bool),
    Ratio(String),
    AfterGb(String),
    SeedOn(bool),
    Hours(String),
    /// "Every member" (false) or "Only some members" (true).
    Restricted(bool),
    ToggleMember(String),
    SaveCategory,
    CategorySaved(Result<String, String>),

    AddFiles,
    FilesPicked(Option<Vec<PathBuf>>),
    Described(Vec<PickedView>),
    AddFolder,
    FolderPicked(Option<Vec<PathBuf>>),
    Scanned(Result<FolderScan, String>),
    Checked(u64, Result<Vec<CandidateView>, String>),

    Toggle(String),
    Category(Target),
    Description(String),
    KeepSeeding(bool),
    Separate(bool),
    Submit,
    Added(Result<String, String>),
    Close,
}

/// A row's state: the engine's check (`CandidateView::state`), or "checking" while it runs.
pub fn state_text(state: &str) -> &'static str {
    match state {
        "ready" => "Ready",
        "already_listed" => "Already listed",
        "type_not_allowed" => "Type not allowed here",
        "too_large" => "Over 10 GB",
        "unreadable" => "Can\u{2019}t be read",
        "link" => "Link, not followed",
        _ => "Checking\u{2026}",
    }
}

fn addable(state: &str) -> bool {
    matches!(state, "ready" | "already_listed" | "checking")
}

/// The categories this device may add to.
pub fn targets(view: &FilesView) -> Vec<Target> {
    view.categories.iter().filter(|c| c.can_add && c.readable).map(|c| Target { id: c.id.clone(), name: c.name.clone() }).collect()
}

/// The category Add files adds to: the one filtered to if it takes files, or else the first that does.
pub fn add_target(view: &FilesView, filter: Option<&str>) -> Option<Target> {
    let all = targets(view);
    filter.and_then(|f| all.iter().find(|t| t.id == f).cloned()).or_else(|| all.into_iter().next())
}

impl AddFiles {
    pub fn state_of(&self, f: &PickedView) -> String {
        self.checked.get(&f.path).map_or_else(|| "checking".to_string(), |c| c.state.clone())
    }

    pub fn ticked(&self) -> Vec<&PickedView> {
        self.found.iter().filter(|f| self.on.contains(&f.path) && addable(&self.state_of(f))).collect()
    }

    /// The main button's label: `Add 3 files · seed 1 listed`, or the files still being checked.
    pub fn cta(&self) -> String {
        let ticked = self.ticked();
        let checking = ticked.iter().filter(|f| self.state_of(f) == "checking").count();
        let fresh = ticked.iter().filter(|f| self.state_of(f) == "ready").count();
        let listed = ticked.len() - fresh - checking;
        let files = |n: usize| if n == 1 { "file" } else { "files" };
        if checking > 0 {
            format!("Checking {checking} {}\u{2026}", files(checking))
        } else if ticked.is_empty() {
            "Add files".into()
        } else if listed > 0 {
            format!("Add {fresh} {} \u{b7} seed {listed} listed", files(fresh))
        } else {
            format!("Add {fresh} {}", files(fresh))
        }
    }

    pub fn ready(&self) -> bool {
        let t = self.ticked();
        !t.is_empty() && t.iter().all(|f| self.state_of(f) != "checking")
    }
}

impl AddFolder {
    pub fn state_of(&self, path: &str, flag: &str) -> String {
        if flag == "link" || flag == "too_large" {
            return flag.to_string();
        }
        self.checked.get(path).map_or_else(|| "checking".to_string(), |c| c.state.clone())
    }

    pub fn ticked(&self) -> Vec<&dissent_core::tracker::folders::FolderFile> {
        let Some(scan) = &self.scan else { return Vec::new() };
        scan.files.iter().filter(|f| self.on.contains(&f.path) && addable(&self.state_of(&f.path, &f.flag))).collect()
    }

    pub fn checking(&self) -> usize {
        self.ticked().iter().filter(|f| self.state_of(&f.path, &f.flag) == "checking").count()
    }

    pub fn cta(&self) -> String {
        let n = self.ticked().len();
        let files = if n == 1 { "file" } else { "files" };
        match self.checking() {
            0 if self.separate => format!("Add {n} {files}"),
            0 => format!("List folder \u{b7} {n} {files}"),
            c => format!("Checking {c}\u{2026}"),
        }
    }
}

fn parse<T: std::str::FromStr>(s: &str) -> Result<T, String> {
    s.parse().map_err(|_| format!("bad id {s}"))
}

/// Checks `paths` against `category`; the files that can go become listable.
fn check(engine: &Engine, community: &str, category: &str, paths: Vec<PathBuf>, generation: u64) -> Task<super::Msg> {
    let (engine, community, category) = (engine.clone(), community.to_owned(), category.to_owned());
    Task::perform(
        async move {
            let (c, k) = (parse::<CommunityId>(&community)?, parse::<CategoryId>(&category)?);
            engine.prepare_listing(c, k, paths).await.map_err(|e| e.to_string())
        },
        move |r| super::Msg::Add(Msg::Checked(generation, r)),
    )
}

fn files(n: usize) -> &'static str {
    if n == 1 {
        "file"
    } else {
        "files"
    }
}

impl State {
    fn community_shown(&self) -> Option<String> {
        match &self.page {
            Some(Page::Tracker { community }) => Some(community.clone()),
            _ => None,
        }
    }

    pub(super) fn update_add(&mut self, msg: Msg, engine: &Engine) -> Task<super::Msg> {
        let wrap = |m: Msg| super::Msg::Add(m);
        match msg {
            Msg::NewCategory => {
                if let Some(community) = self.community_shown() {
                    let members = community
                        .parse::<CommunityId>()
                        .ok()
                        .and_then(|id| engine.community_view(id).ok())
                        .map(|v| v.members.into_iter().filter(|m| !m.banned && !m.storage).map(|m| (m.root_id, m.display_name)).collect())
                        .unwrap_or_default();
                    let draft = CategoryDraft { members, ..CategoryDraft::default() };
                    self.adding = Some(Adding { community, title: "New category".into(), form: Form::Category(draft), busy: false, error: None });
                }
                Task::none()
            }
            Msg::AddFiles => Task::perform((self.picker)(Pick::Files { title: "Add files".into() }), move |p| wrap(Msg::FilesPicked(p))),
            Msg::FilesPicked(None) => Task::none(),
            Msg::FilesPicked(Some(paths)) => {
                let engine = engine.clone();
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            engine.allow_paths(paths.iter().cloned());
                            engine.describe_paths(&paths).into_iter().filter(|p| !p.is_dir).collect()
                        })
                        .await
                        .unwrap_or_default()
                    },
                    move |found| wrap(Msg::Described(found)),
                )
            }
            Msg::Described(found) => {
                let (Some(community), Some(view)) = (self.community_shown(), self.catalog()) else { return Task::none() };
                let Some(target) = add_target(view, self.filters.category.as_deref()) else { return Task::none() };
                if found.is_empty() {
                    return Task::none();
                }
                let tags = view.categories.iter().find(|c| c.id == target.id).map(|c| c.default_tags.iter().map(|t| format!("#{t}")).collect::<Vec<_>>().join(" ")).unwrap_or_default();
                let paths: Vec<PathBuf> = found.iter().map(|f| PathBuf::from(&f.path)).collect();
                let on = found.iter().map(|f| f.path.clone()).collect();
                self.add_check += 1;
                let task = check(engine, &community, &target.id, paths, self.add_check);
                let title = format!("Add files to {}", target.name);
                let form = AddFiles { found, on, checked: BTreeMap::new(), category: target.id, tags, description: String::new(), keep_seeding: true, check: self.add_check };
                self.adding = Some(Adding { community, title, form: Form::Files(form), busy: false, error: None });
                task
            }
            Msg::AddFolder => Task::perform((self.picker)(Pick::Folder { title: "Add folder".into() }), move |p| wrap(Msg::FolderPicked(p))),
            Msg::FolderPicked(None) => Task::none(),
            Msg::FolderPicked(Some(mut picked)) => {
                let (Some(community), Some(view)) = (self.community_shown(), self.catalog()) else { return Task::none() };
                let (Some(folder), Some(target)) = (picked.pop(), add_target(view, self.filters.category.as_deref())) else { return Task::none() };
                let filter = self.filters.category.clone();
                let form = AddFolder { scan: None, on: BTreeSet::new(), checked: BTreeMap::new(), category: target.id, tag: String::new(), separate: false, check: 0, folder: folder.clone() };
                let title = format!("Add folder {}", folder.file_name().map_or_else(|| folder.display().to_string(), |n| n.to_string_lossy().into_owned()));
                self.adding = Some(Adding { community: community.clone(), title, form: Form::Folder(form), busy: true, error: None });
                let engine = engine.clone();
                Task::perform(
                    async move {
                        let c = parse::<CommunityId>(&community)?;
                        let filter = filter.map(|f| parse::<CategoryId>(&f)).transpose()?;
                        engine.allow_paths([folder.clone()]);
                        engine.scan_folder(c, folder, filter).await.map_err(|e| e.to_string())
                    },
                    move |r| wrap(Msg::Scanned(r)),
                )
            }
            Msg::Scanned(r) => {
                let Some(a) = self.adding.as_mut() else { return Task::none() };
                let Form::Folder(f) = &mut a.form else { return Task::none() };
                a.busy = false;
                match r {
                    Err(e) => {
                        a.error = Some(e);
                        Task::none()
                    }
                    Ok(scan) => {
                        // Flagged files (hidden, system, may hold a password) start unticked, as on the web.
                        f.on = scan.files.iter().filter(|x| x.flag.is_empty()).map(|x| x.path.clone()).collect();
                        f.tag = scan.tag.clone();
                        let paths: Vec<PathBuf> = scan.files.iter().filter(|x| x.flag != "link" && x.flag != "too_large").map(|x| PathBuf::from(&x.path)).collect();
                        engine.allow_paths(paths.iter().cloned());
                        f.scan = Some(scan);
                        self.add_check += 1;
                        f.check = self.add_check;
                        check(engine, &a.community, &f.category, paths, f.check)
                    }
                }
            }
            Msg::Checked(generation, r) => {
                let Some(a) = self.adding.as_mut() else { return Task::none() };
                let (checked, current) = match &mut a.form {
                    Form::Files(f) => (&mut f.checked, f.check),
                    Form::Folder(f) => (&mut f.checked, f.check),
                    Form::Category(_) => return Task::none(),
                };
                if generation != current {
                    return Task::none();
                }
                match r {
                    Ok(found) => checked.extend(found.into_iter().map(|c| (c.path.clone(), c))),
                    Err(e) => a.error = Some(e),
                }
                Task::none()
            }
            Msg::Close => {
                self.adding = None;
                Task::none()
            }
            Msg::CategorySaved(Ok(id)) => {
                self.adding = None;
                self.filters.apply(Change::Category(Some(id)));
                Task::batch([Task::done(super::Msg::Out(Out::Toast("Category saved".into()))), Task::done(super::Msg::Done(Ok(())))])
            }
            Msg::Added(Ok(toast)) => {
                self.adding = None;
                Task::batch([Task::done(super::Msg::Out(Out::Toast(toast))), Task::done(super::Msg::Done(Ok(())))])
            }
            Msg::CategorySaved(Err(e)) | Msg::Added(Err(e)) => {
                if let Some(a) = self.adding.as_mut() {
                    a.busy = false;
                    a.error = Some(e);
                }
                Task::none()
            }
            other => self.edit(other, engine),
        }
    }

    /// A change inside the open dialog, or its submit.
    fn edit(&mut self, msg: Msg, engine: &Engine) -> Task<super::Msg> {
        let wrap = |m: Msg| super::Msg::Add(m);
        let Some(a) = self.adding.as_mut() else { return Task::none() };
        match (&mut a.form, msg) {
            (Form::Category(d), Msg::Name(s)) => d.name = s,
            (Form::Category(d), Msg::ToggleType(t)) => {
                if !d.types.remove(&t) {
                    d.types.insert(t);
                }
            }
            (Form::Category(d), Msg::Tags(s)) => d.tags = s,
            (Form::Category(d), Msg::Who(w)) => d.who = w,
            (Form::Category(d), Msg::RatioOn(on)) => d.ratio_on = on,
            (Form::Category(d), Msg::Ratio(s)) => d.ratio = s,
            (Form::Category(d), Msg::AfterGb(s)) => d.after_gb = s,
            (Form::Category(d), Msg::SeedOn(on)) => d.seed_on = on,
            (Form::Category(d), Msg::Hours(s)) => d.hours = s,
            (Form::Category(d), Msg::Restricted(on)) => d.restricted = on,
            (Form::Category(d), Msg::ToggleMember(m)) => {
                if !d.picked.remove(&m) {
                    d.picked.insert(m);
                }
            }
            (Form::Category(d), Msg::SaveCategory | Msg::Submit) => {
                let input = match d.input() {
                    Ok(i) => i,
                    Err(e) => {
                        a.error = Some(e);
                        return Task::none();
                    }
                };
                a.busy = true;
                a.error = None;
                let (engine, community) = (engine.clone(), a.community.clone());
                return Task::perform(
                    async move {
                        let c = parse::<CommunityId>(&community)?;
                        engine.create_category(c, input).await.map(|id| id.to_string()).map_err(|e| e.to_string())
                    },
                    move |r| wrap(Msg::CategorySaved(r)),
                );
            }
            (Form::Files(f), Msg::Toggle(p)) => {
                if !f.on.remove(&p) {
                    f.on.insert(p);
                }
            }
            (Form::Folder(f), Msg::Toggle(p)) => {
                if !f.on.remove(&p) {
                    f.on.insert(p);
                }
            }
            (Form::Files(f), Msg::Tags(s)) => f.tags = s,
            (Form::Folder(f), Msg::Tags(s)) => f.tag = s,
            (Form::Files(f), Msg::Description(s)) => f.description = s.chars().take(2000).collect(),
            (Form::Files(f), Msg::KeepSeeding(on)) => f.keep_seeding = on,
            (Form::Folder(f), Msg::Separate(on)) => f.separate = on,
            (Form::Files(f), Msg::Category(t)) if t.id != f.category => {
                f.category = t.id;
                f.checked.clear();
                self.add_check += 1;
                f.check = self.add_check;
                let paths = f.found.iter().map(|x| PathBuf::from(&x.path)).collect();
                return check(engine, &a.community, &f.category, paths, f.check);
            }
            (Form::Folder(f), Msg::Category(t)) if t.id != f.category => {
                f.category = t.id;
                f.checked.clear();
                self.add_check += 1;
                f.check = self.add_check;
                let paths = f.scan.iter().flat_map(|s| &s.files).filter(|x| x.flag != "link" && x.flag != "too_large").map(|x| PathBuf::from(&x.path)).collect();
                return check(engine, &a.community, &f.category, paths, f.check);
            }
            (Form::Files(f), Msg::Submit) if f.ready() => {
                let tags = tags_of(&f.tags);
                let items: Vec<AddItem> = f.ticked().iter().map(|x| AddItem { path: x.path.clone(), tags: tags.clone(), description: f.description.clone() }).collect();
                let limit = if f.keep_seeding { SeedLimit::Forever } else { SeedLimit::Ratio(1000) };
                let n = items.len();
                a.busy = true;
                a.error = None;
                let (engine, community, category) = (engine.clone(), a.community.clone(), f.category.clone());
                return Task::perform(
                    async move {
                        let (c, k) = (parse::<CommunityId>(&community)?, parse::<CategoryId>(&category)?);
                        engine.list_files(c, k, items, limit).await.map_err(|e| e.to_string())?;
                        Ok(format!("{n} {} added", files(n)))
                    },
                    move |r| wrap(Msg::Added(r)),
                );
            }
            (Form::Folder(f), Msg::Submit) if f.checking() == 0 && !f.ticked().is_empty() => {
                let tags = tags_of(&f.tag);
                let ticked = f.ticked();
                let n = ticked.len();
                let (engine, community, category, root, separate) = (engine.clone(), a.community.clone(), f.category.clone(), f.folder.clone(), f.separate);
                let relative: Vec<String> = ticked.iter().map(|x| x.relative.clone()).collect();
                let items: Vec<AddItem> = ticked.iter().map(|x| AddItem { path: x.path.clone(), tags: tags.clone(), description: String::new() }).collect();
                a.busy = true;
                a.error = None;
                return Task::perform(
                    async move {
                        let (c, k) = (parse::<CommunityId>(&community)?, parse::<CategoryId>(&category)?);
                        if separate {
                            engine.list_files(c, k, items, SeedLimit::Forever).await.map_err(|e| e.to_string())?;
                            Ok(format!("{n} {} added", files(n)))
                        } else {
                            engine.list_folder(c, k, root, relative, tags, String::new(), SeedLimit::Forever).await.map_err(|e| e.to_string())?;
                            Ok(format!("Folder listed \u{b7} {n} {}", files(n)))
                        }
                    },
                    move |r| wrap(Msg::Added(r)),
                );
            }
            _ => {}
        }
        Task::none()
    }
}

// ---- Drawing ----

fn label<'a, M: 'a>(s: &'a str) -> Element<'a, M> {
    text(s.to_uppercase()).size(tokens::FS_META).font(fonts::SEMIBOLD).style(style::text::muted).into()
}

fn field<'a>(title: &'a str, input: impl Into<Element<'a, super::Msg>>) -> Element<'a, super::Msg> {
    column![label(title), input.into()].spacing(tokens::S1).into()
}

fn hint<'a, M: 'a>(s: impl text::IntoFragment<'a>) -> Element<'a, M> {
    text(s).size(tokens::FS_SM).style(style::text::muted).into()
}

fn select_style(theme: &Theme, status: pick_list::Status) -> pick_list::Style {
    let p = Palette::of(theme);
    pick_list::Style {
        text_color: p.text,
        placeholder_color: p.muted,
        handle_color: p.muted,
        background: Background::Color(p.input),
        border: Border { color: if matches!(status, pick_list::Status::Opened { .. }) { p.accent } else { p.input_border }, width: 1.0, radius: tokens::R2.into() },
    }
}

/// A file's row: tick, extension tile, name, size and the check's verdict.
fn file_row<'a>(path: &'a str, ext: &'a str, name: String, size: u64, state: String, on: bool) -> Element<'a, super::Msg> {
    let can = addable(&state);
    let mut tick = checkbox(on && can).size(18).style(style::checkbox::field);
    if can {
        tick = tick.on_toggle(move |_| super::Msg::Add(Msg::Toggle(path.to_owned())));
    }
    let tile = container(text(if ext.is_empty() { "FILE" } else { ext }).size(10).font(fonts::BOLD).color(iced::Color::WHITE))
        .center_x(36)
        .center_y(28)
        .style(|_| container::Style { background: Some(Background::Color(crate::ui::avatar::oklch(0.45, 0.14, 220.0))), border: iced::border::rounded(4.0), ..Default::default() });
    let verdict = text(state_text(&state)).size(tokens::FS_SM).font(fonts::SEMIBOLD).width(160).align_x(Alignment::End).style(match state.as_str() {
        "ready" => style::text::success,
        "already_listed" => style::text::accent,
        "checking" => style::text::muted,
        _ => style::text::danger,
    });
    container(
        row![tick, tile, text(name).size(tokens::FS_UI).font(fonts::MEDIUM).style(style::text::strong).width(Length::Fill).wrapping(text::Wrapping::None), hint(format_bytes(size as f64)), verdict]
            .spacing(tokens::S3)
            .align_y(Alignment::Center),
    )
    .padding([tokens::S2, tokens::S3])
    .style(|t: &Theme| {
        let p = Palette::of(t);
        container::Style { background: Some(Background::Color(p.panel)), border: Border { color: p.border, width: 1.0, radius: tokens::R2.into() }, ..Default::default() }
    })
    .into()
}

fn chip<'a>(t: &'a str, on: bool) -> Element<'a, super::Msg> {
    button(text(t).size(tokens::FS_SM))
        .on_press(super::Msg::Add(Msg::ToggleType(t.to_owned())))
        .padding([4.0, tokens::S3])
        .style(move |theme: &Theme, status| {
            let p = Palette::of(theme);
            let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: (on || hovered).then_some(Background::Color(if on { p.selected } else { p.hover })),
                text_color: if on { p.text_strong } else { p.muted },
                border: Border { color: if on { p.accent } else { p.border }, width: 1.0, radius: tokens::PILL.into() },
                ..Default::default()
            }
        })
        .into()
}

fn small_input<'a>(value: &'a str, on: fn(String) -> Msg, enabled: bool) -> Element<'a, super::Msg> {
    let mut i = text_input("", value).width(80).padding([6.0, tokens::S2]).size(tokens::FS_UI).style(style::input::default);
    if enabled {
        i = i.on_input(move |s| super::Msg::Add(on(s)));
    }
    i.into()
}

/// The open add dialog, as a layer over the page.
pub fn layer<'a>(state: &'a State) -> Option<Layer<'a, super::Msg>> {
    let a = state.adding.as_ref()?;
    let view = state.catalog();
    let close = super::Msg::Add(Msg::Close);
    let primary = |label: String, on: Option<Msg>| modal::btn(label, on.map(super::Msg::Add), Kind::Primary);
    let cancel = modal::btn("Cancel", Some(close.clone()), Kind::Ghost);
    let error: Option<Element<'a, super::Msg>> = a.error.as_deref().map(|e| text(e).size(tokens::FS_SM).style(style::text::danger).into());
    let dialog: Element<'a, super::Msg> = match &a.form {
        Form::Category(d) => {
            let types = iced::widget::Row::with_children(view.map_or(&[][..], |v| v.all_types.as_slice()).iter().map(|t| chip(t, d.types.contains(t))))
                .spacing(tokens::S2)
                .wrap();
            let ratio = row![
                checkbox(d.ratio_on).size(20).style(style::checkbox::field).on_toggle(|on| super::Msg::Add(Msg::RatioOn(on))),
                text("Ask for a ratio of at least").size(tokens::FS_UI),
                small_input(&d.ratio, Msg::Ratio, d.ratio_on),
                text("after").size(tokens::FS_UI),
                small_input(&d.after_gb, Msg::AfterGb, d.ratio_on),
                text("GB").size(tokens::FS_UI),
            ]
            .spacing(tokens::S2)
            .align_y(Alignment::Center);
            let seed = row![
                checkbox(d.seed_on).size(20).style(style::checkbox::field).on_toggle(|on| super::Msg::Add(Msg::SeedOn(on))),
                text("Ask people to seed for").size(tokens::FS_UI),
                small_input(&d.hours, Msg::Hours, d.seed_on),
                text("h after they download").size(tokens::FS_UI),
            ]
            .spacing(tokens::S2)
            .align_y(Alignment::Center);
            let mut dlg = modal::dialog("New category")
                .description("Signed by you when saved.")
                .wide()
                .close(&state.icons, close.clone())
                .push(field("Name", modal::input("Category name", &d.name).on_input(|s| super::Msg::Add(Msg::Name(s))).on_submit(super::Msg::Add(Msg::SaveCategory))))
                .push(column![label("Allowed types"), types, hint("None picked allows every type.")].spacing(tokens::S2))
                .push(field("Default tags", modal::input("#stable #signed", &d.tags).on_input(|s| super::Msg::Add(Msg::Tags(s)))))
                .push(visible_to(d))
                .push(field(
                    "Who can add",
                    pick_list(WHO, Some(d.who), |w| super::Msg::Add(Msg::Who(w))).text_size(tokens::FS_UI).padding([tokens::S2, tokens::S3]).width(Length::Fill).style(select_style),
                ))
                .push(column![label("Rules for downloading"), ratio, seed, hint("Rules are requests every app enforces for its own member. They hold among honest clients, not against a modified one.")].spacing(tokens::S2));
            if let Some(e) = error {
                dlg = dlg.push(e);
            }
            dlg.action(cancel).action(primary("Save category".into(), (!a.busy).then_some(Msg::SaveCategory))).into()
        }
        Form::Files(f) => {
            let mut rows = column![].spacing(tokens::S1);
            for x in &f.found {
                let state_now = f.state_of(x);
                let mut item = column![file_row(&x.path, &x.ext, x.name.clone(), x.size, state_now.clone(), f.on.contains(&x.path))].spacing(4);
                if state_now == "already_listed" && f.on.contains(&x.path) {
                    let by = f.checked.get(&x.path).and_then(|c| c.listed_by.clone()).unwrap_or_default();
                    item = item.push(container(hint(format!("Already listed by {by} with the same fingerprint. You\u{2019}ll seed that listing instead of adding a second one, and your uploads still count for you."))).padding(iced::Padding { left: 76.0, ..Default::default() }));
                }
                rows = rows.push(item);
            }
            let all = view.map(targets).unwrap_or_default();
            let chosen = all.iter().find(|t| t.id == f.category).cloned();
            let keep = row![
                checkbox(f.keep_seeding).size(20).style(style::checkbox::field).on_toggle(|on| super::Msg::Add(Msg::KeepSeeding(on))),
                column![text("Keep seeding after one full copy has gone out").size(tokens::FS_UI).style(style::text::strong), hint("Off: stops once members have received one full copy from you.")],
            ]
            .spacing(tokens::S3)
            .align_y(Alignment::Center);
            let mut dlg = modal::dialog(a.title.as_str())
                .description("The files are encrypted for this server\u{2019}s members and seeded from this computer.")
                .wide()
                .close(&state.icons, close.clone())
                .push(rows)
                .push(field("Tags", modal::input("#stable #windows", &f.tags).on_input(|s| super::Msg::Add(Msg::Tags(s)))))
                .push(field("Category", pick_list(all, chosen, |t| super::Msg::Add(Msg::Category(t))).text_size(tokens::FS_UI).padding([tokens::S2, tokens::S3]).width(Length::Fill).style(select_style)))
                .push(field("Description", modal::input("", &f.description).on_input(|s| super::Msg::Add(Msg::Description(s)))))
                .push(keep)
                .push(hint("The listing is signed by you and shared with members only. Files go exactly as they are, photo details included, so their fingerprint matches."));
            if let Some(e) = error {
                dlg = dlg.push(e);
            }
            dlg.action(cancel).action(primary(f.cta(), (!a.busy && f.ready()).then_some(Msg::Submit))).into()
        }
        Form::Folder(f) => {
            let mut dlg = modal::dialog(a.title.as_str())
                .description("Its files stay where they are and are seeded from this folder, with no copy.")
                .wide()
                .close(&state.icons, close.clone());
            match &f.scan {
                None if a.error.is_none() => dlg = dlg.push(hint("Looking through the folder\u{2026}")),
                None => {}
                Some(scan) => {
                    let mut rows = column![].spacing(tokens::S1);
                    for x in &scan.files {
                        let name = if x.flag.is_empty() || x.flag == "link" || x.flag == "too_large" {
                            x.relative.clone()
                        } else {
                            format!("{} \u{b7} {}", x.relative, flag_text(&x.flag))
                        };
                        rows = rows.push(file_row(&x.path, &x.ext, name, x.size, f.state_of(&x.path, &x.flag), f.on.contains(&x.path)));
                    }
                    if scan.files.is_empty() {
                        rows = rows.push(hint("No files to add in this folder."));
                    }
                    let all = view.map(targets).unwrap_or_default();
                    let chosen = all.iter().find(|t| t.id == f.category).cloned();
                    let pick = pick_list(all, chosen, |t| super::Msg::Add(Msg::Category(t))).text_size(tokens::FS_UI).padding([tokens::S2, tokens::S3]).width(Length::Fill).style(select_style);
                    let fields = row![
                        container(field("Category", pick)).width(Length::FillPortion(1)),
                        container(field("Tag", modal::input("", &f.tag).on_input(|s| super::Msg::Add(Msg::Tags(s))))).width(Length::FillPortion(1)),
                    ]
                    .spacing(tokens::S3);
                    let how = column![
                        row![
                            radio("List as one folder", false, Some(f.separate), |s| super::Msg::Add(Msg::Separate(s))).size(16).text_size(tokens::FS_UI).style(style::radio::default),
                            hint("Members see what is inside and download it whole."),
                        ]
                        .spacing(tokens::S2)
                        .align_y(Alignment::Center),
                        radio("List each file separately", true, Some(f.separate), |s| super::Msg::Add(Msg::Separate(s))).size(16).text_size(tokens::FS_UI).style(style::radio::default),
                    ]
                    .spacing(4);
                    dlg = dlg
                        .push(crate::ui::scroll(rows).height(Length::Shrink))
                        .push(fields)
                        .push(how)
                        .push(hint("Every member can download these. Files go exactly as they are, photo details included. Keep the folder where it is, or they stop being seeded."));
                }
            }
            if let Some(e) = error {
                dlg = dlg.push(e);
            }
            let ok = !a.busy && f.scan.is_some() && f.checking() == 0 && !f.ticked().is_empty();
            dlg.action(cancel).action(primary(f.cta(), ok.then_some(Msg::Submit))).into()
        }
    };
    Some(Layer::new(dialog, Some(close)))
}

/// "Visible to" (`data-visible-to`): every member, or only the members ticked here, the owner and admins.
fn visible_to(d: &CategoryDraft) -> Element<'_, super::Msg> {
    let pick = |label: &'static str, on: bool| radio(label, on, Some(d.restricted), |r| super::Msg::Add(Msg::Restricted(r))).size(16).text_size(tokens::FS_UI).style(style::radio::default);
    let mut col = column![label("Visible to"), pick("Every member", false), pick("Only some members", true)].spacing(tokens::S2);
    if d.restricted {
        let mut list = column![].spacing(4);
        for (root, name) in &d.members {
            list = list.push(
                checkbox(d.picked.contains(root))
                    .label(name.as_str())
                    .size(20)
                    .text_size(tokens::FS_UI)
                    .style(style::checkbox::field)
                    .on_toggle(move |_| super::Msg::Add(Msg::ToggleMember(root.clone()))),
            );
        }
        list = list.push(hint("Owner and admins always see it. Its files have their own key; members who are not listed never get it, and seeders never hold the files."));
        col = col.push(container(list).padding(iced::Padding { left: tokens::S6, ..Default::default() }));
    }
    col = col.push(hint("Fixed once the category is made."));
    col.into()
}

fn flag_text(flag: &str) -> &'static str {
    match flag {
        "hidden" => "Hidden",
        "system" => "System file",
        "credentials" => "May hold a password or key",
        _ => "",
    }
}
