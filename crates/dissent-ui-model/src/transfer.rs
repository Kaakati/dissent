//! How a file transfer reads, wherever it shows (a chat card, a picture tile, the Transfers page, a tracker file's
//! page): one phase, one percentage, one detail line. The speed, the time left and stalled detection come from
//! [`Meter`], which the UI feeds with each progress report it sees, so every view says the same thing about the same
//! transfer.

use std::collections::{HashMap, VecDeque};

use crate::format::{format_bytes, format_rate, format_size};

/// No new bytes for this long and a running transfer says it is stalled instead of showing a frozen bar.
pub const STALL_AFTER_MS: u64 = 15_000;
/// The speed is the average over this window, so one slow or fast report does not swing it.
pub const RATE_WINDOW_MS: u64 = 8_000;
/// The speed needs reports spanning at least this long before it shows.
const RATE_MIN_SPAN_MS: u64 = 1_000;
/// A time left past this is not worth stating.
const ETA_MAX_SECS: u64 = 99 * 3600;

/// Where a transfer stands, in the words every view uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Asked for, not started yet: the engine has it queued.
    Queued,
    /// A file being sent is encrypted into this device's store, before its message goes out.
    Preparing,
    /// Looking for a device that has the file, or connecting to one.
    Connecting,
    /// Bytes are arriving or leaving.
    Moving,
    /// Running, and no bytes for [`STALL_AFTER_MS`].
    Stalled,
    Paused,
    Done,
    Failed,
    /// Not enough disk space: a failure with its own fix.
    DiskFull,
    Cancelled,
}

impl Phase {
    /// The engine's attachment state (`AttachmentView::state`) as a phase. `None` for a file not asked for
    /// (`available`, `too_large`), which has no transfer to show.
    pub fn of_attachment(state: &str) -> Option<Phase> {
        Some(match state {
            "downloading" => Phase::Moving,
            "preparing" => Phase::Preparing,
            "waiting" => Phase::Connecting,
            "paused" => Phase::Paused,
            "downloaded" => Phase::Done,
            "failed" => Phase::Failed,
            "disk_full" => Phase::DiskFull,
            "cancelled" => Phase::Cancelled,
            _ => return None,
        })
    }

    /// The engine's transfer state (`TransferView::state`) as a phase.
    pub fn of_transfer(state: &str) -> Phase {
        match state {
            "active" => Phase::Moving,
            "waiting" => Phase::Connecting,
            "paused" => Phase::Paused,
            "done" => Phase::Done,
            "failed" => Phase::Failed,
            "disk_full" => Phase::DiskFull,
            "cancelled" => Phase::Cancelled,
            _ => Phase::Queued,
        }
    }

    /// A moving transfer that has gone quiet reads as stalled.
    pub fn with_stall(self, stalled: bool) -> Phase {
        if self == Phase::Moving && stalled {
            Phase::Stalled
        } else {
            self
        }
    }

    /// Whether the bar shows: the transfer has started and is not over.
    pub fn shows_bar(self) -> bool {
        matches!(self, Phase::Preparing | Phase::Moving | Phase::Stalled | Phase::Paused | Phase::Connecting)
    }

    /// The colour role of the bar and the line.
    pub fn tone(self) -> LineTone {
        match self {
            Phase::Preparing | Phase::Moving | Phase::Queued | Phase::Connecting => LineTone::Active,
            Phase::Stalled => LineTone::Warn,
            Phase::Paused | Phase::Cancelled => LineTone::Quiet,
            Phase::Done => LineTone::Success,
            Phase::Failed | Phase::DiskFull => LineTone::Danger,
        }
    }

    /// The short word a picture tile's badge or a table's route cell shows.
    pub fn badge(self) -> &'static str {
        match self {
            Phase::Queued => "Queued",
            Phase::Preparing => "Preparing",
            Phase::Connecting => "Connecting",
            Phase::Moving => "",
            Phase::Stalled => "Stalled",
            Phase::Paused => "Paused",
            Phase::Done => "Done",
            Phase::Failed | Phase::DiskFull => "Retry",
            Phase::Cancelled => "Cancelled",
        }
    }
}

/// The colour role of a transfer's bar and status line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineTone {
    Active,
    Warn,
    Quiet,
    Success,
    Danger,
}

/// What a progress line says: a fixed-width percentage, then the words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// "42%", or empty when a percentage would say nothing (queued, done, failed).
    pub percent: String,
    pub detail: String,
    pub tone: LineTone,
}

/// The inputs of a [`Line`]: what the engine says, plus what the meter worked out.
#[derive(Clone, Copy, Debug, Default)]
pub struct Reading<'a> {
    /// 0 to 1.
    pub progress: f64,
    /// The file's size in bytes, 0 when unknown.
    pub size: u64,
    /// Bytes per second now, when known.
    pub rate_bps: Option<f64>,
    /// How long no bytes have come, once that is past [`STALL_AFTER_MS`].
    pub stalled_ms: Option<u64>,
    /// Upload (sending) rather than download.
    pub upload: bool,
    /// Why it failed, in the engine's words.
    pub error: Option<&'a str>,
}

/// "42%": the progress, rounded down so 100% shows only when the file is complete.
pub fn percent_label(progress: f64) -> String {
    let p = if progress.is_nan() { 0.0 } else { progress.clamp(0.0, 1.0) };
    format!("{}%", (p * 100.0).floor() as u32)
}

/// A short span: "8 s", "4 min", "1 h 20 min".
pub fn span_label(secs: u64) -> String {
    if secs < 60 {
        format!("{secs} s")
    } else if secs < 3600 {
        format!("{} min", (secs + 30) / 60)
    } else {
        let h = secs / 3600;
        let m = (secs % 3600 + 30) / 60;
        if m == 0 || m == 60 {
            format!("{} h", if m == 60 { h + 1 } else { h })
        } else {
            format!("{h} h {m} min")
        }
    }
}

/// The time left at `rate_bps` for `remaining` bytes: "about 2 min left". `None` when there is no useful estimate.
pub fn eta_label(remaining: u64, rate_bps: f64) -> Option<String> {
    if !(rate_bps.is_finite() && rate_bps >= 1.0) {
        return None;
    }
    let secs = (remaining as f64 / rate_bps).ceil() as u64;
    if secs > ETA_MAX_SECS {
        return None;
    }
    Some(if secs < 5 { "a few seconds left".into() } else if secs < 60 { format!("{} left", span_label(secs)) } else { format!("about {} left", span_label(secs)) })
}

/// The progress line of a transfer in `phase`.
pub fn line(phase: Phase, r: &Reading<'_>) -> Line {
    let size = (r.size > 0).then_some(r.size);
    let done = (r.progress.clamp(0.0, 1.0) * r.size as f64) as u64;
    let of = match size {
        Some(s) => format!("{} of {}", format_bytes(done as f64), format_size(Some(s))),
        None => String::new(),
    };
    let pct = percent_label(r.progress);
    let (percent, detail) = match phase {
        Phase::Queued => (String::new(), "Queued".to_string()),
        Phase::Preparing => (pct, join(vec!["Preparing".into(), of])),
        Phase::Connecting => (String::new(), if r.upload { "Waiting for the other side to connect".into() } else { "Looking for a device that has it".into() }),
        Phase::Moving => {
            let mut parts = vec![of];
            if let Some(rate) = r.rate_bps.filter(|r| *r >= 1.0) {
                parts.push(format_rate(rate));
                if let Some(eta) = size.and_then(|s| eta_label(s.saturating_sub(done), rate)) {
                    parts.push(eta);
                }
            } else if r.progress <= 0.0 {
                parts.push(if r.upload { "Starting to send".into() } else { "Starting".into() });
            }
            (pct, join(parts))
        }
        Phase::Stalled => {
            let quiet = r.stalled_ms.map_or_else(String::new, |ms| format!(" for {}", span_label(ms / 1000)));
            let who = if r.upload { "the other side" } else { "the sender" };
            (pct, format!("Stalled: no data{quiet}. Waiting for {who} to come back"))
        }
        Phase::Paused => (pct, join(vec!["Paused".into(), of])),
        Phase::Done => (String::new(), match size {
            Some(s) => format!("{} {}", if r.upload { "Sent" } else { "Done" }, format_size(Some(s))),
            None => if r.upload { "Sent".into() } else { "Done".into() },
        }),
        Phase::Failed => (String::new(), r.error.filter(|e| !e.is_empty()).map_or_else(|| "Failed. Try again".to_string(), str::to_owned)),
        Phase::DiskFull => (String::new(), "Not enough disk space. Free some space and retry".into()),
        Phase::Cancelled => (String::new(), "Cancelled".into()),
    };
    Line { percent, detail, tone: phase.tone() }
}

/// Where a file this device sent stands, as the engine follows it (`dissent_core::UploadView`), with the file's size.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Outgoing {
    /// Devices it is being sent to now.
    pub sending_to: u32,
    /// How far the furthest of them is, 0 to 1.
    pub progress: f64,
    pub rate_bps: u64,
    /// Devices that had a whole copy from this device.
    pub delivered: u32,
    pub size: u64,
}

/// The line of a file this device sent, and whether it has a bar: "Uploading · 1.2 MB of 3.0 MB · 2.1 MB/s" while it
/// goes to someone, then "Delivered to 2 devices" once whole copies went out, and "Sent. No one has downloaded it yet"
/// before anyone fetched it. Only bytes this device served count: a copy fetched from someone else is not seen here.
pub fn upload_line(o: &Outgoing) -> (Line, bool) {
    if o.sending_to > 0 {
        let reading = Reading { progress: o.progress, size: o.size, rate_bps: (o.rate_bps > 0).then_some(o.rate_bps as f64), upload: true, ..Default::default() };
        let moving = line(Phase::Moving, &reading);
        let to = if o.sending_to > 1 { format!("Uploading to {} devices", o.sending_to) } else { "Uploading".into() };
        return (Line { detail: join(vec![to, moving.detail]), ..moving }, true);
    }
    let line = match o.delivered {
        0 => Line { percent: String::new(), detail: "Sent. No one has downloaded it yet".into(), tone: LineTone::Quiet },
        n => Line { percent: String::new(), detail: format!("Delivered to {n} {}", if n == 1 { "device" } else { "devices" }), tone: LineTone::Success },
    };
    (line, false)
}

fn join(parts: Vec<String>) -> String {
    parts.into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" · ")
}

/// The speed and stall clock of one transfer, fed with its progress as reports arrive. Pure: the caller passes the
/// time.
#[derive(Clone, Debug, Default)]
pub struct Meter {
    /// `(ms, bytes)` within [`RATE_WINDOW_MS`] of the newest, oldest first.
    samples: VecDeque<(u64, u64)>,
    /// The most bytes seen, and when that count last grew.
    bytes: u64,
    moved_ms: u64,
}

impl Meter {
    /// A meter that starts counting at `now_ms` with `bytes` already done.
    pub fn new(now_ms: u64, bytes: u64) -> Self {
        Self { samples: VecDeque::from([(now_ms, bytes)]), bytes, moved_ms: now_ms }
    }

    /// Notes `bytes` done at `now_ms`. A count lower than before (a restart of the transfer) starts the meter again.
    pub fn note(&mut self, now_ms: u64, bytes: u64) {
        if bytes < self.bytes {
            *self = Meter::new(now_ms, bytes);
            return;
        }
        if bytes > self.bytes {
            self.bytes = bytes;
            self.moved_ms = now_ms;
        }
        self.samples.push_back((now_ms, bytes));
        while self.samples.len() > 2 && self.samples.front().is_some_and(|(at, _)| now_ms.saturating_sub(*at) > RATE_WINDOW_MS) {
            self.samples.pop_front();
        }
    }

    /// Bytes per second over the window, as of `now_ms`. `None` until reports span a second. Quiet time since the
    /// newest report counts, so a transfer that stops slows down instead of keeping its last speed.
    pub fn rate_bps(&self, now_ms: u64) -> Option<f64> {
        let (first_ms, first) = *self.samples.front()?;
        let span = now_ms.saturating_sub(first_ms);
        if span < RATE_MIN_SPAN_MS || self.stalled_ms(now_ms).is_some() {
            return None;
        }
        Some(self.bytes.saturating_sub(first) as f64 * 1000.0 / span as f64)
    }

    /// How long no bytes have come, once that is at least [`STALL_AFTER_MS`].
    pub fn stalled_ms(&self, now_ms: u64) -> Option<u64> {
        let quiet = now_ms.saturating_sub(self.moved_ms);
        (quiet >= STALL_AFTER_MS).then_some(quiet)
    }
}

/// What a meter says about a transfer now.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Live {
    pub rate_bps: Option<f64>,
    pub stalled_ms: Option<u64>,
}

impl Live {
    /// A coarse key of what the line shows, for a view cache: the speed to a tenth of its unit, whole seconds.
    pub fn key(&self) -> (u64, u64) {
        (self.rate_bps.map_or(0, |r| (r / 102.4).round() as u64 + 1), self.stalled_ms.map_or(0, |ms| ms / 1000 + 1))
    }
}

/// One [`Meter`] per running transfer, by id.
#[derive(Clone, Debug, Default)]
pub struct Meters {
    by_id: HashMap<String, Meter>,
}

impl Meters {
    /// Notes `bytes` done for `id` at `now_ms`, starting its meter if it has none.
    pub fn note(&mut self, id: &str, now_ms: u64, bytes: u64) {
        match self.by_id.get_mut(id) {
            Some(m) => m.note(now_ms, bytes),
            None => {
                self.by_id.insert(id.to_owned(), Meter::new(now_ms, bytes));
            }
        }
    }

    /// Starts a meter for `id` if it has none, so a transfer that never reports still shows as stalled.
    pub fn ensure(&mut self, id: &str, now_ms: u64, bytes: u64) {
        if !self.by_id.contains_key(id) {
            self.by_id.insert(id.to_owned(), Meter::new(now_ms, bytes));
        }
    }

    /// The speed and stall of `id` as of `now_ms`; nothing for a transfer with no meter.
    pub fn live(&self, id: &str, now_ms: u64) -> Live {
        self.by_id.get(id).map_or_else(Live::default, |m| Live { rate_bps: m.rate_bps(now_ms), stalled_ms: m.stalled_ms(now_ms) })
    }

    /// Keeps the meters whose id `keep` says still moves.
    pub fn retain(&mut self, keep: impl Fn(&str) -> bool) {
        self.by_id.retain(|id, _| keep(id));
    }

    pub fn is_empty(&self) -> bool {
        self.by_id.is_empty()
    }
}

/// Where the bytes go, for a route hint. `Unknown` says nothing rather than guess.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    Direct,
    Relayed,
    Unknown,
}

impl Route {
    /// The engine's route word (`FileSourceView::route`).
    pub fn of(word: &str) -> Route {
        match word {
            "direct" => Route::Direct,
            "relay" | "relayed" => Route::Relayed,
            _ => Route::Unknown,
        }
    }

    /// The hint under a transfer: true for both kinds, since a relay passes sealed bytes it cannot read.
    pub fn hint(self) -> &'static str {
        match self {
            Route::Direct => "Direct, device to device",
            Route::Relayed => "Through a relay, still end-to-end encrypted",
            Route::Unknown => "Peer to peer, end-to-end encrypted",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::MB;

    #[test]
    fn percent_never_says_done_early() {
        assert_eq!(percent_label(0.0), "0%");
        assert_eq!(percent_label(0.427), "42%");
        assert_eq!(percent_label(0.999), "99%");
        assert_eq!(percent_label(1.0), "100%");
        assert_eq!(percent_label(f64::NAN), "0%");
        assert_eq!(percent_label(7.0), "100%");
    }

    #[test]
    fn spans_and_time_left_read_short() {
        assert_eq!(span_label(8), "8 s");
        assert_eq!(span_label(150), "3 min");
        assert_eq!(span_label(3600), "1 h");
        assert_eq!(span_label(4800), "1 h 20 min");
        assert_eq!(span_label(7170), "2 h");
        assert_eq!(eta_label(10 * MB, MB as f64).as_deref(), Some("10 s left"));
        assert_eq!(eta_label(MB, MB as f64).as_deref(), Some("a few seconds left"));
        assert_eq!(eta_label(120 * MB, MB as f64).as_deref(), Some("about 2 min left"));
        assert_eq!(eta_label(MB, 0.0), None, "no speed, no estimate");
        assert_eq!(eta_label(u64::MAX, 1.0), None, "past 99 hours is not worth saying");
    }

    #[test]
    fn a_moving_line_has_sizes_speed_and_time_left() {
        let r = Reading { progress: 0.5, size: 20 * MB, rate_bps: Some(2.0 * MB as f64), ..Default::default() };
        let l = line(Phase::Moving, &r);
        assert_eq!(l.percent, "50%");
        assert_eq!(l.detail, "10.0 MB of 20.0 MB · 2.0 MB/s · 5 s left");
        assert_eq!(l.tone, LineTone::Active);
        let start = line(Phase::Moving, &Reading { size: MB, ..Default::default() });
        assert_eq!(start.detail, "0 B of 1.0 MB · Starting");
    }

    #[test]
    fn every_phase_says_where_it_stands() {
        let r = Reading { progress: 0.25, size: 4 * MB, stalled_ms: Some(42_000), error: Some("Could not reach a device that has this file."), ..Default::default() };
        assert_eq!(line(Phase::Stalled, &r).detail, "Stalled: no data for 42 s. Waiting for the sender to come back");
        assert_eq!(line(Phase::Stalled, &r).tone, LineTone::Warn);
        assert_eq!(line(Phase::Paused, &r).detail, "Paused · 1.0 MB of 4.0 MB");
        assert_eq!(line(Phase::Paused, &r).percent, "25%");
        assert_eq!(line(Phase::Failed, &r).detail, "Could not reach a device that has this file.");
        assert_eq!(line(Phase::Failed, &Reading::default()).detail, "Failed. Try again");
        assert_eq!(line(Phase::Done, &r).detail, "Done 4.0 MB");
        assert_eq!(line(Phase::Done, &Reading { upload: true, ..r }).detail, "Sent 4.0 MB");
        assert_eq!(line(Phase::Connecting, &r).detail, "Looking for a device that has it");
        assert!(line(Phase::Done, &r).percent.is_empty(), "a finished transfer has no percentage");
        assert_eq!(line(Phase::DiskFull, &r).tone, LineTone::Danger);
        assert_eq!(line(Phase::Cancelled, &r).tone, LineTone::Quiet);
    }

    #[test]
    fn a_file_being_sent_reads_preparing_then_uploading_then_delivered() {
        let prep = line(Phase::of_attachment("preparing").expect("a phase"), &Reading { progress: 0.45, size: 4 * MB, ..Default::default() });
        assert_eq!(prep.percent, "45%");
        assert_eq!(prep.detail, "Preparing · 1.8 MB of 4.0 MB");
        assert!(Phase::Preparing.shows_bar());
        let mut o = Outgoing { sending_to: 1, progress: 0.5, rate_bps: 2 * MB, delivered: 0, size: 4 * MB };
        let (up, bar) = upload_line(&o);
        assert!(bar);
        assert_eq!((up.percent.as_str(), up.detail.as_str()), ("50%", "Uploading · 2.0 MB of 4.0 MB · 2.0 MB/s · a few seconds left"));
        o.sending_to = 3;
        assert!(upload_line(&o).0.detail.starts_with("Uploading to 3 devices · "));
        o.sending_to = 0;
        let (waiting, bar) = upload_line(&o);
        assert!(!bar);
        assert_eq!((waiting.detail.as_str(), waiting.tone), ("Sent. No one has downloaded it yet", LineTone::Quiet));
        o.delivered = 1;
        assert_eq!(upload_line(&o).0.detail, "Delivered to 1 device");
        o.delivered = 2;
        let (done, _) = upload_line(&o);
        assert_eq!((done.detail.as_str(), done.tone), ("Delivered to 2 devices", LineTone::Success));
    }

    #[test]
    fn states_map_to_phases() {
        assert_eq!(Phase::of_attachment("downloading"), Some(Phase::Moving));
        assert_eq!(Phase::of_attachment("available"), None);
        assert_eq!(Phase::of_transfer("active").with_stall(true), Phase::Stalled);
        assert_eq!(Phase::of_transfer("paused").with_stall(true), Phase::Paused, "a paused transfer is not stalled");
        assert!(Phase::Stalled.shows_bar() && !Phase::Done.shows_bar() && !Phase::Failed.shows_bar());
    }

    #[test]
    fn the_meter_averages_and_notices_a_stall() {
        let mut m = Meter::new(0, 0);
        assert_eq!(m.rate_bps(500), None, "under a second of reports");
        m.note(1_000, MB);
        m.note(2_000, 2 * MB);
        assert_eq!(m.rate_bps(2_000), Some(MB as f64));
        assert_eq!(m.stalled_ms(2_000 + STALL_AFTER_MS - 1), None);
        assert_eq!(m.stalled_ms(2_000 + STALL_AFTER_MS), Some(STALL_AFTER_MS));
        assert_eq!(m.rate_bps(2_000 + STALL_AFTER_MS), None, "a stalled transfer has no speed");
        // Reports with no new bytes do not reset the stall clock.
        m.note(10_000, 2 * MB);
        assert_eq!(m.stalled_ms(17_000), Some(15_000));
        m.note(17_500, 3 * MB);
        assert_eq!(m.stalled_ms(17_500), None);
    }

    #[test]
    fn the_meter_forgets_old_reports_and_restarts() {
        let mut m = Meter::new(0, 0);
        for s in 1..=20u64 {
            m.note(s * 1000, s * MB);
        }
        let rate = m.rate_bps(20_000).expect("a speed");
        assert!((rate - MB as f64).abs() < 1.0, "steady 1 MB/s, got {rate}");
        m.note(21_000, 0);
        assert_eq!(m.rate_bps(21_000), None, "a lower count starts again");
    }

    #[test]
    fn meters_follow_each_transfer_by_id() {
        let mut ms = Meters::default();
        assert_eq!(ms.live("a", 0), Live::default());
        ms.ensure("a", 0, 0);
        ms.ensure("a", 5_000, 99);
        assert_eq!(ms.live("a", STALL_AFTER_MS).stalled_ms, Some(STALL_AFTER_MS), "ensure never resets a meter");
        ms.note("b", 0, 0);
        ms.note("b", 2_000, 2 * MB);
        assert_eq!(ms.live("b", 2_000).rate_bps, Some(MB as f64));
        assert_ne!(ms.live("b", 2_000).key(), Live::default().key());
        ms.retain(|id| id == "b");
        assert_eq!(ms.live("a", STALL_AFTER_MS), Live::default());
        assert!(!ms.is_empty());
    }

    #[test]
    fn routes_never_claim_more_than_is_known() {
        assert_eq!(Route::of("direct"), Route::Direct);
        assert_eq!(Route::of("relayed"), Route::Relayed);
        assert_eq!(Route::of(""), Route::Unknown);
        assert!(Route::Unknown.hint().contains("Peer to peer"));
    }
}
