//! The Transfers page (`components/transfers/*`): Active, Completed and Failed tabs, a row per transfer with its
//! actions, and the storage panel (store meter, largest file accepted, auto-accept, download folder).

use dissent_core::{StoreStats, TransferView};
use dissent_ui_model::format::{format_bytes, MB};
use dissent_ui_model::transfer::{self, Line, Live, Phase, Reading};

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

/// A row's action buttons, by state: running pauses, paused resumes, failed retries, done shows its folder. A file this
/// device is sending runs while others fetch it; nothing here pauses or cancels their downloads.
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
    if t.direction == "upload" && t.state == "active" {
        return Vec::new();
    }
    match t.state.as_str() {
        "active" => vec![Action::Pause, Action::Cancel],
        "paused" => vec![Action::Resume, Action::Cancel],
        "failed" => vec![Action::Retry, Action::Remove],
        "done" if t.local_path.is_some() => vec![Action::Reveal, Action::Remove],
        "done" => vec![Action::Remove],
        _ => vec![Action::Cancel],
    }
}

/// The progress line under a transfer and whether it has a bar: the same words a message's card uses for the same
/// state, with the speed from the engine (a tracker download) or this page's meter, the time left, and a stall once no
/// bytes came for a while. `progress` is the latest report.
pub fn line_of(t: &TransferView, progress: f64, live: Live) -> (Line, bool) {
    let phase = Phase::of_transfer(&t.state).with_stall(live.stalled_ms.is_some());
    let engine_rate = (t.rate_bps > 0 && live.stalled_ms.is_none()).then_some(t.rate_bps as f64);
    let reading = Reading {
        progress,
        size: t.size,
        rate_bps: engine_rate.or(live.rate_bps),
        stalled_ms: live.stalled_ms,
        upload: t.direction == "upload",
        error: t.error.as_deref(),
    };
    (transfer::line(phase, &reading), phase.shows_bar())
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
