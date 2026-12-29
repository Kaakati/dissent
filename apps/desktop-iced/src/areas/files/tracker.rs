//! The server's file tracker (`components/files/files-page.tsx`): Browse, My seeding and Uploads tabs; category, type,
//! tag and health filters; search; a sortable table; a pager; the file page. The rules here are pure, so the unit tests
//! pin them the way the driver's `filepages` section did.

use std::collections::{HashMap, HashSet};

use dissent_core::tracker::catalog::{FilesView, ListingView};

/// Per-page choices; the default is 25.
pub const PAGE_SIZES: [usize; 4] = [15, 25, 50, 75];
pub const DEFAULT_PAGE_SIZE: usize = 25;
/// The tags the filter offers: the most used ones.
pub const TOP_TAGS: usize = 16;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Browse,
    Seeding,
    Uploads,
}

impl Tab {
    pub const ALL: [Tab; 3] = [Tab::Browse, Tab::Seeding, Tab::Uploads];

    pub fn label(self) -> &'static str {
        match self {
            Tab::Browse => "Browse",
            Tab::Seeding => "My seeding",
            Tab::Uploads => "Uploads",
        }
    }

    pub fn holds(self, l: &ListingView) -> bool {
        match self {
            Tab::Browse => true,
            Tab::Seeding => matches!(l.local.as_str(), "seeding" | "paused"),
            Tab::Uploads => l.mine,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Health {
    #[default]
    All,
    Well,
    Needs,
    Dead,
}

impl Health {
    pub const ALL: [(Health, &'static str, &'static str); 4] =
        [(Health::All, "All", ""), (Health::Well, "Seeded well", "5+ seeders"), (Health::Needs, "Needs seeders", "1–4"), (Health::Dead, "No seeders", "0")];

    pub fn of(l: &ListingView) -> Health {
        match l.seeders {
            5.. => Health::Well,
            1..=4 => Health::Needs,
            0 => Health::Dead,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortKey {
    Name,
    Category,
    Size,
    #[default]
    Seeders,
    Leechers,
    Completed,
    Added,
    Uploader,
}

impl SortKey {
    pub const ALL: [SortKey; 8] =
        [SortKey::Name, SortKey::Category, SortKey::Size, SortKey::Seeders, SortKey::Leechers, SortKey::Completed, SortKey::Added, SortKey::Uploader];

    pub fn label(self) -> &'static str {
        match self {
            SortKey::Name => "Name",
            SortKey::Category => "Category",
            SortKey::Size => "Size",
            SortKey::Seeders => "Seeders",
            SortKey::Leechers => "Leechers",
            SortKey::Completed => "Completed",
            SortKey::Added => "Added",
            SortKey::Uploader => "Uploader",
        }
    }
}

/// What the list shows. Kept while the area lives, as the web UI kept its store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filters {
    pub tab: Tab,
    /// `None` is all categories.
    pub category: Option<String>,
    pub hidden_types: HashSet<String>,
    pub tag: Option<String>,
    pub health: Health,
    pub sort: SortKey,
    pub desc: bool,
    pub query: String,
    /// 1 is the first.
    pub page: usize,
    pub page_size: usize,
    /// The listing whose page is open.
    pub open: Option<String>,
}

impl Default for Filters {
    fn default() -> Self {
        Self {
            tab: Tab::Browse,
            category: None,
            hidden_types: HashSet::new(),
            tag: None,
            health: Health::All,
            sort: SortKey::Seeders,
            desc: true,
            query: String::new(),
            page: 1,
            page_size: DEFAULT_PAGE_SIZE,
            open: None,
        }
    }
}

/// A change of what the list shows. Every one but a page turn and opening a listing starts again from page 1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Tab(Tab),
    Category(Option<String>),
    ToggleType(String),
    Tag(String),
    Health(Health),
    /// A header press: the same column flips the order, another sorts by it, largest first.
    Sort(SortKey),
    Query(String),
    Page(usize),
    PageSize(usize),
    Open(Option<String>),
}

impl Filters {
    pub fn apply(&mut self, change: Change) {
        let back_to_first = !matches!(change, Change::Page(_) | Change::Open(_));
        match change {
            Change::Tab(t) => {
                self.tab = t;
                self.open = None;
            }
            Change::Category(c) => self.category = c,
            Change::ToggleType(t) => {
                if !self.hidden_types.remove(&t) {
                    self.hidden_types.insert(t);
                }
            }
            Change::Tag(t) => self.tag = if self.tag.as_deref() == Some(&t) { None } else { Some(t) },
            Change::Health(h) => self.health = h,
            Change::Sort(k) => {
                self.desc = if self.sort == k { !self.desc } else { true };
                self.sort = k;
            }
            Change::Query(q) => self.query = q,
            Change::Page(p) => self.page = p.max(1),
            Change::PageSize(n) => self.page_size = if PAGE_SIZES.contains(&n) { n } else { DEFAULT_PAGE_SIZE },
            Change::Open(o) => self.open = o,
        }
        if back_to_first {
            self.page = 1;
        }
    }

    /// The listings this shows, filtered and sorted. A page turn needs none of this again: call it when the view or the
    /// filters change.
    pub fn rows<'a>(&self, view: &'a FilesView) -> Vec<&'a ListingView> {
        let cats: HashMap<&str, &str> = view.categories.iter().map(|c| (c.id.as_str(), c.name.as_str())).collect();
        let q = self.query.trim().to_lowercase();
        let q_tag = q.trim_start_matches('#');
        let mut list: Vec<&ListingView> = view
            .listings
            .iter()
            .filter(|l| {
                self.tab.holds(l)
                    && self.category.as_ref().is_none_or(|c| &l.category == c)
                    && !self.hidden_types.contains(&l.kind)
                    && self.tag.as_ref().is_none_or(|t| l.tags.contains(t))
                    && (self.health == Health::All || Health::of(l) == self.health)
                    && (q.is_empty() || l.name.to_lowercase().contains(&q) || l.tags.iter().any(|t| t.contains(q_tag)))
            })
            .collect();
        let cat = |l: &ListingView| cats.get(l.category.as_str()).copied().unwrap_or("").to_string();
        list.sort_by(|a, b| {
            let c = match self.sort {
                SortKey::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                SortKey::Category => cat(a).cmp(&cat(b)),
                SortKey::Size => a.size.cmp(&b.size),
                SortKey::Seeders => a.seeders.cmp(&b.seeders),
                SortKey::Leechers => a.leechers.cmp(&b.leechers),
                SortKey::Completed => a.completed.cmp(&b.completed),
                SortKey::Added => a.added_ms.cmp(&b.added_ms),
                SortKey::Uploader => a.lister_name.to_lowercase().cmp(&b.lister_name.to_lowercase()),
            };
            if self.desc {
                c.reverse()
            } else {
                c
            }
        });
        list
    }

    /// A list that shrank past this page moves to its last page, and stays there if it grows again.
    pub fn clamp_page(&mut self, rows: usize) {
        self.page = self.page.min(pages(rows, self.page_size));
    }
}

/// How many pages `rows` fill: at least one.
pub fn pages(rows: usize, size: usize) -> usize {
    rows.div_ceil(size.max(1)).max(1)
}

/// The index range page `page` shows.
pub fn page_range(rows: usize, page: usize, size: usize) -> std::ops::Range<usize> {
    let page = page.clamp(1, pages(rows, size));
    let start = (page - 1) * size;
    start..(start + size).min(rows)
}

/// Which page numbers to offer: the first, the last, and those around this one. `None` stands for a gap.
pub fn page_numbers(page: usize, pages: usize) -> Vec<Option<usize>> {
    let mut out = Vec::new();
    for n in 1..=pages {
        if n == 1 || n == pages || n.abs_diff(page) <= 1 {
            out.push(Some(n));
        } else if out.last() != Some(&None) {
            out.push(None);
        }
    }
    out
}

/// The most used tags, most used first.
pub fn top_tags(view: &FilesView) -> Vec<String> {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for l in &view.listings {
        for t in &l.tags {
            *counts.entry(t).or_default() += 1;
        }
    }
    let mut tags: Vec<(&str, usize)> = counts.into_iter().collect();
    tags.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    tags.into_iter().take(TOP_TAGS).map(|(t, _)| t.to_string()).collect()
}

/// "Level 2 · Regular".
pub fn level_label(view: &FilesView) -> String {
    let s = &view.standing;
    if s.level_name.is_empty() {
        format!("Level {}", s.level)
    } else {
        format!("Level {} · {}", s.level, s.level_name)
    }
}

/// The tab counts: every listing, those seeded here, those listed from here.
pub fn tab_count(view: &FilesView, tab: Tab) -> usize {
    view.listings.iter().filter(|l| tab.holds(l)).count()
}
