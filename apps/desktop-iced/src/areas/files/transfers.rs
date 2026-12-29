//! The Transfers page (`components/transfers/*`): Active, Completed and Failed tabs, a row per transfer with its
//! actions, and the storage panel (store meter, largest file accepted, auto-accept, download folder).

use dissent_core::{StoreStats, TransferView};
use dissent_ui_model::format::{format_bytes, format_rate, MB};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Active,
    Done,
    Failed,
}

impl Tab {
    pub const ALL: [Tab; 3] = [Tab::Active, Tab::Done, Tab::Failed];

    pub fn label(self) -> &'static str {
        match self {
            Tab::Active => "Active",
            Tab::Done => "Completed",
            Tab::Failed => "Failed",
        }
    }

    pub fn empty(self) -> &'static str {
        match self {
            Tab::Active => "No active transfers.",
            Tab::Done => "No completed transfers.",
            Tab::Failed => "No failed transfers.",
        }
    }

    pub fn holds(self, t: &TransferView) -> bool {
        match self {
            Tab::Active => matches!(t.state.as_str(), "active" | "paused" | "waiting"),
            Tab::Done => t.state == "done",
            Tab::Failed => t.state == "failed",
        }
    }
}

/// The transfers one tab lists, in the engine's order.
pub fn of_tab(all: &[TransferView], tab: Tab) -> Vec<&TransferView> {
    all.iter().filter(|t| tab.holds(t)).collect()
}

/// A row's action buttons, by state: running pauses, paused resumes, failed retries, done shows its folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Pause,
    Resume,
    Retry,
    Cancel,
    Remove,
    Reveal,
}

impl Action {
    pub fn label(self) -> &'static str {
        match self {
            Action::Pause => "Pause",
            Action::Resume => "Resume",
            Action::Retry => "Retry",
            Action::Cancel => "Cancel",
            Action::Remove => "Remove from list",
            Action::Reveal => "Show in folder",
        }
    }
}

pub fn actions(t: &TransferView) -> Vec<Action> {
    match t.state.as_str() {
        "active" => vec![Action::Pause, Action::Cancel],
        "paused" => vec![Action::Resume, Action::Cancel],
        "failed" => vec![Action::Retry, Action::Remove],
        "done" if t.local_path.is_some() => vec![Action::Reveal, Action::Remove],
        "done" => vec![Action::Remove],
        _ => vec![Action::Cancel],
    }
}

/// The status line under the bar: "42% · 1.2 MB/s" while running, the error when failed.
pub fn status_text(t: &TransferView) -> String {
    let pct = ((t.progress.clamp(0.0, 1.0)) * 100.0).round();
    match t.state.as_str() {
        "active" if t.rate_bps > 0 => format!("{pct}% · {}", format_rate(t.rate_bps as f64)),
        "active" => format!("{pct}%"),
        "paused" => format!("Paused · {pct}%"),
        "waiting" => "Waiting for a source".into(),
        "failed" => t.error.clone().unwrap_or_else(|| "Failed".into()),
        "done" => "Done".into(),
        other => other.into(),
    }
}

/// The type tile: the extension in capitals, or FILE.
pub fn ext_label(name: &str) -> String {
    let ext = dissent_ui_model::format::ext_of(name);
    if ext.is_empty() {
        "FILE".into()
    } else {
        ext.to_uppercase()
    }
}

pub fn direction(t: &TransferView) -> &'static str {
    if t.direction == "upload" {
        "↑ Upload"
    } else {
        "↓ Download"
    }
}

/// The auto-accept choices.
pub const AUTO_ACCEPT: [(Option<u64>, &str); 4] = [(Some(25 * MB), "25 MB"), (Some(50 * MB), "50 MB"), (Some(100 * MB), "100 MB"), (None, "Always ask")];

/// One segment of the store meter.
#[derive(Clone, Debug, PartialEq)]
pub struct Segment {
    pub label: &'static str,
    pub bytes: u64,
    /// Share of the budget, 0 to 1; 0 when there is no budget.
    pub share: f32,
}

/// The meter's segments: shared, downloaded, partial.
pub fn segments(s: &StoreStats) -> Vec<Segment> {
    let share = |b: u64| if s.budget_bytes == 0 { 0.0 } else { (b as f64 / s.budget_bytes as f64).min(1.0) as f32 };
    [("Files you shared", s.shared_bytes), ("Files you downloaded", s.downloaded_bytes), ("Partial and cancelled", s.partial_bytes)]
        .into_iter()
        .map(|(label, bytes)| Segment { label, bytes, share: share(bytes) })
        .collect()
}

pub fn used_label(s: &StoreStats) -> String {
    format_bytes(s.used_bytes as f64)
}
