//! User settings rules from the web UI (`components/settings/*.tsx`, `components/voice/accelerator.ts`,
//! `components/voice/mic-monitor.ts`, `lib/dials.ts`, `lib/identity.ts`): the push-to-talk key as an accelerator and
//! its label, the mic meter's scale, the guardian threshold wording, the offline-delivery status line, the network
//! page's status rows, relay rows and Hide-my-IP texts, and the custom relay check. No window and no engine: the
//! callers pass plain values in.

use std::collections::BTreeMap;

// ---- push to talk ----

/// Physical key codes that are modifiers on their own: the binder waits for the key they are held with.
const MODIFIER_CODES: [&str; 13] = [
    "ControlLeft",
    "ControlRight",
    "ShiftLeft",
    "ShiftRight",
    "AltLeft",
    "AltRight",
    "MetaLeft",
    "MetaRight",
    "SuperLeft",
    "SuperRight",
    "OSLeft",
    "OSRight",
    "CapsLock",
];

/// The modifiers held with a key press.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Held {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub meta: bool,
}

/// The accelerator of a key press, as `voice_settings` stores it (`Control+KeyV`), from the W3C code of the physical
/// key. `None` for a modifier on its own or an unknown key.
pub fn accelerator(code: &str, held: Held) -> Option<String> {
    if code.is_empty() || MODIFIER_CODES.contains(&code) || code.starts_with("Unidentified") {
        return None;
    }
    let mut parts: Vec<&str> = Vec::new();
    if held.ctrl {
        parts.push("Control");
    }
    if held.alt {
        parts.push("Alt");
    }
    if held.shift {
        parts.push("Shift");
    }
    if held.meta {
        parts.push("Super");
    }
    parts.push(code);
    Some(parts.join("+"))
}

/// An accelerator as a short label: `Control+KeyV` reads "Ctrl + V"; none reads "Set a key".
pub fn key_label(accel: Option<&str>) -> String {
    let Some(accel) = accel.filter(|a| !a.is_empty()) else { return "Set a key".into() };
    accel
        .split('+')
        .map(|part| {
            let part = part.replace("Control", "Ctrl").replace("Super", "Win");
            if let Some(rest) = part.strip_prefix("Key") {
                rest.to_string()
            } else if let Some(rest) = part.strip_prefix("Digit") {
                rest.to_string()
            } else if let Some(rest) = part.strip_prefix("Numpad") {
                format!("Num {rest}")
            } else {
                part
            }
        })
        .collect::<Vec<_>>()
        .join(" + ")
}

// ---- mic meter ----

/// The sensitivity track and meter scale, in dBFS. Anything quieter reads as the bottom of the track.
pub const SCALE_MIN: f32 = -80.0;
pub const SCALE_MAX: f32 = -10.0;
/// The level shown while the microphone is closed.
pub const SILENT_DB: f32 = -100.0;
/// No level for this long means the microphone is closed, so the meter falls to silence.
pub const SILENT_AFTER_MS: u64 = 400;
/// Bars in the mic test meter.
pub const METER_BARS: usize = 40;

/// The position of a level on the track, 0 to 1.
pub fn level_position(db: f32) -> f32 {
    ((db - SCALE_MIN) / (SCALE_MAX - SCALE_MIN)).clamp(0.0, 1.0)
}

/// How many of the meter's bars are lit at this level.
pub fn lit_bars(db: f32) -> usize {
    (level_position(db) * METER_BARS as f32).round() as usize
}

/// The line under the sensitivity track.
pub fn sensitivity_note(auto: bool) -> &'static str {
    if auto {
        "Following the room noise. The handle shows the threshold in use."
    } else {
        "Drag the handle to set the level. Green shows your mic."
    }
}

/// The note under a fixed input profile.
pub fn preset_note(studio: bool) -> &'static str {
    if studio {
        "Studio sends the microphone unprocessed: no noise suppression, echo cancellation or gain control."
    } else {
        "Voice Isolation uses strong noise suppression, with echo cancellation and gain control."
    }
}

// ---- recovery ----

/// The most guardians a person may name.
pub const MAX_GUARDIANS: usize = 16;
const WORDS: [&str; 17] =
    ["Zero", "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine", "Ten", "Eleven", "Twelve", "Thirteen", "Fourteen", "Fifteen", "Sixteen"];

fn word(n: usize) -> String {
    WORDS.get(n).map_or_else(|| n.to_string(), |w| (*w).to_string())
}

/// What a threshold of `threshold` out of `count` guardians means.
pub fn threshold_hint(threshold: usize, count: usize) -> String {
    if threshold <= 1 {
        "Any one guardian can move your identity. Fast, but a single compromised friend is enough.".into()
    } else {
        format!(
            "{} of your {} guardians must approve. One lost or unreachable guardian won’t lock you out.",
            word(threshold),
            word(count).to_lowercase()
        )
    }
}

/// The threshold after a guardian is removed: never above the guardians left, never below one.
pub fn threshold_after_remove(threshold: usize, left: usize) -> usize {
    threshold.min(left.max(1)).max(1)
}

/// Whether a guardian list can be signed.
pub fn guardians_savable(count: usize, threshold: usize) -> bool {
    count > 0 && (1..=count).contains(&threshold)
}

/// "3 shared servers", or "Contact" for none.
pub fn shared_label(shared: usize) -> String {
    if shared == 0 {
        "Contact".into()
    } else {
        format!("{shared} shared server{}", if shared == 1 { "" } else { "s" })
    }
}

// ---- offline delivery ----

/// "1 message", "3 messages".
pub fn plural(n: u64, noun: &str) -> String {
    format!("{n} {noun}{}", if n == 1 { "" } else { "s" })
}

/// An inbox, as its status line needs it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InboxLine {
    pub reachable: bool,
    pub serving: bool,
    pub own_device: bool,
    pub envelopes: u64,
    pub key_packages: u64,
}

/// One line on what an inbox holds for you, or why it holds nothing. `size` is the formatted byte count.
pub fn inbox_status_line(line: InboxLine, size: &str) -> String {
    if !line.reachable {
        return "Not answering right now. Messages wait on your contacts’ devices until it is back.".into();
    }
    if !line.serving && line.own_device {
        return "Not holding your messages. Turn on “Hold my own messages” on that device.".into();
    }
    if !line.serving {
        return "Not holding your messages. Its owner has to turn this on for you.".into();
    }
    let held = if line.envelopes > 0 { format!("{} waiting · {size}", plural(line.envelopes, "message")) } else { "Nothing waiting".into() };
    format!("{held} · {} for new conversations", plural(line.key_packages, "key"))
}

/// A host notice's line on the Offline delivery page: a device started or stopped holding your messages.
pub fn inbox_notice_text(name: &str, on: bool) -> String {
    if on {
        format!("{name} now holds your messages while you are offline.")
    } else {
        format!("{name} stopped holding your messages while you are offline.")
    }
}

// ---- network ----

/// The most relays a person adds, as `dissent_app::network` checks.
pub const MAX_CUSTOM_RELAYS: usize = 16;
/// The most relays a person may pin.
pub const PIN_LIMIT: usize = 30;
/// How often the status and relay list refresh while the page is open.
pub const NET_REFRESH_MS: u64 = 15_000;
/// How often the home relay is read while the IP is hidden.
pub const HOME_REFRESH_MS: u64 = 5_000;
/// The guide for running a relay for your servers.
pub const HOSTING_GUIDE: &str = "https://github.com/Kaakati/dissent/blob/main/packaging/README.md";

/// Checks a relay typed into "Add relay": a full https URL, not over the limit. Returns its normal form.
pub fn check_custom_relay(typed: &str, count: usize) -> Result<String, String> {
    let url = url::Url::parse(typed.trim()).map_err(|_| "Enter a full URL, for example https://relay.example.org".to_string())?;
    if url.scheme() != "https" {
        return Err("A relay URL must use https.".into());
    }
    if url.host_str().is_none() {
        return Err("Enter a full URL, for example https://relay.example.org".into());
    }
    if count >= MAX_CUSTOM_RELAYS {
        return Err(format!("Up to {MAX_CUSTOM_RELAYS} custom relays."));
    }
    Ok(url.to_string())
}

/// Adds `url` to `list`, or removes it when it is there (Pin / Turn off).
pub fn toggle(list: &[String], url: &str) -> Vec<String> {
    if list.iter().any(|u| u == url) {
        list.iter().filter(|u| *u != url).cloned().collect()
    } else {
        let mut out = list.to_vec();
        out.push(url.to_string());
        out
    }
}

/// Where a relay in the list came from.
pub fn relay_source_text(source: &str, host: Option<&str>) -> String {
    match (source, host) {
        ("hosted", Some(h)) => format!("Hosted by {h}"),
        ("hosted", None) => "Hosted".into(),
        ("custom", _) => "Yours".into(),
        ("community", _) => "Community".into(),
        _ => "number0".into(),
    }
}

/// The state column of a relay row.
pub fn relay_state(off: bool, home: bool, in_use: bool) -> &'static str {
    if off {
        "Off"
    } else if home {
        "Home"
    } else if in_use {
        "In use"
    } else {
        "Not in use"
    }
}

/// The latency column of a relay row.
pub fn relay_latency(off: bool, in_use: bool, latency_ms: Option<u64>) -> String {
    if !in_use || off {
        "—".into()
    } else {
        latency_ms.map_or_else(|| "no reply yet".into(), |ms| format!("{ms} ms"))
    }
}

/// How the last connections were dialled. `None` until the engine reports dials.
pub fn format_dials(by_source: &BTreeMap<String, u64>, failed: u64, last_via: Option<&str>, last_connect_ms: Option<u64>) -> Option<String> {
    if by_source.is_empty() && failed == 0 && last_via.is_none() {
        return None;
    }
    let counts = ["cache", "peer", "seeder", "lan", "dht", "open"]
        .iter()
        .map(|s| format!("{s} {}", by_source.get(*s).copied().unwrap_or(0)))
        .collect::<Vec<_>>()
        .join(" · ");
    let last = last_via.map_or_else(String::new, |via| format!(" · last {via}, {} ms", last_connect_ms.unwrap_or(0)));
    let failed = if failed > 0 { format!(" · {failed} failed") } else { String::new() };
    Some(format!("{counts}{last}{failed}"))
}

/// A whole number with thousands separators, as `toLocaleString('en-US')` writes it.
pub fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// The DHT part of the status grid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DhtLine {
    pub size_estimate: f64,
    pub confidence: f64,
    pub firewalled: bool,
}

/// The rows of the network status grid, label and value.
pub fn net_rows(dht: Option<DhtLine>, peers: usize, relay: Option<&str>, dials: Option<String>) -> Vec<(&'static str, String)> {
    vec![
        ("DHT size", dht.map_or_else(|| "offline".into(), |d| format!("≈ {} nodes", thousands(d.size_estimate.round().max(0.0) as u64)))),
        ("Confidence", dht.map_or_else(|| "—".into(), |d| format!("{}%", (d.confidence * 100.0).round() as i64))),
        ("Reachability", dht.map_or_else(|| "—".into(), |d| if d.firewalled { "firewalled".into() } else { "reachable".into() })),
        ("Peers", peers.to_string()),
        ("Relay", relay.unwrap_or("none").to_string()),
        ("Resolved via", dials.unwrap_or_else(|| "no dials yet".into())),
    ]
}

/// How the IP address is hidden.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IpChoice {
    Off,
    Relays,
    Tor,
}

impl IpChoice {
    pub const ALL: [IpChoice; 3] = [IpChoice::Off, IpChoice::Relays, IpChoice::Tor];

    pub fn of(hide_ip: bool, tor: bool) -> Self {
        match (hide_ip, tor) {
            (false, _) => IpChoice::Off,
            (true, false) => IpChoice::Relays,
            (true, true) => IpChoice::Tor,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            IpChoice::Off => "Off",
            IpChoice::Relays => "Hide behind relays",
            IpChoice::Tor => "Hide through Tor",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            IpChoice::Off => "Direct connections, the fastest. The people you talk to can see your IP address.",
            IpChoice::Relays => "Everything goes through a relay, so the people you talk to never see your IP address. The relay sees it, and when and with whom you connect, but not what you send.",
            IpChoice::Tor => "Everything also goes through Tor: the one built into Dissent, or your own. The relays see a Tor exit, not you. Slow: voice may lag or drop, and video isn’t practical. If Tor stops, Dissent goes offline rather than connect directly.",
        }
    }

    /// The confirm button's label.
    pub fn confirm_label(self) -> &'static str {
        match self {
            IpChoice::Off => "Show my IP address",
            IpChoice::Relays => "Hide behind relays",
            IpChoice::Tor => "Hide through Tor",
        }
    }

    /// The question asked before switching to this choice.
    pub fn confirm(self, socks: &str, builtin: bool) -> String {
        const RESTART: &str = "Your connection restarts now, which ends a call you are in.";
        match self {
            IpChoice::Off => format!("Show your IP address again? Direct connections come back, which are faster. {RESTART}"),
            IpChoice::Relays => format!(
                "Hide your IP address behind relays? Everything will go through a relay. Calls and file transfers get slower, and the relay sees your IP address and when and with whom you connect, but not what you send. {RESTART}"
            ),
            IpChoice::Tor => {
                let intro = if builtin {
                    "Dissent starts its built-in Tor, which takes a few seconds to connect the first time.".to_string()
                } else {
                    format!("Tor must be running on this computer at {socks}.")
                };
                format!(
                    "Hide your IP address through Tor? {intro} Everything goes through it, so it is slow: voice may lag and video isn’t practical. If Tor stops, Dissent goes offline instead of connecting directly. {RESTART}"
                )
            }
        }
    }
}

/// Which Tor carries everything: the label and hint of each choice.
pub fn tor_choice(builtin: bool) -> (&'static str, &'static str) {
    if builtin {
        ("Built into Dissent", "Nothing to install. It starts with Dissent and takes a few seconds to connect the first time.")
    } else {
        ("My own Tor", "Tor, or Tor Browser while it is open, running on this computer.")
    }
}

/// What Tor reported, for the status line.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TorLine {
    pub ok: Option<bool>,
    pub builtin: bool,
    pub socks: Option<String>,
    pub error: Option<String>,
    pub obsolete: bool,
}

/// The line under Hide my IP address while it is on.
pub fn hide_ip_status(choice: IpChoice, tor: Option<&TorLine>, home: Option<&str>, socks: &str) -> String {
    if choice == IpChoice::Relays {
        return match home {
            Some(h) => format!("Connected through relay {h}. Peers can’t see your IP address; the relay can."),
            None => "Connecting through a relay…".into(),
        };
    }
    let Some(t) = tor else { return "Connecting to Tor…".into() };
    if t.obsolete {
        return "Tor stopped: update Dissent. The Tor network no longer accepts this version of its built-in Tor. Nothing is sent until you update.".into();
    }
    match t.ok {
        Some(false) if t.builtin => format!("{} Nothing is sent until it can.", t.error.as_deref().unwrap_or("The built-in Tor can’t connect yet.")),
        Some(false) => format!(
            "Can’t reach Tor at {}: {}. Nothing is sent until it can.",
            t.socks.as_deref().unwrap_or(socks),
            t.error.as_deref().unwrap_or("no answer")
        ),
        Some(true) => format!(
            "Connected through Tor{}. The relay sees a Tor exit, not your IP address.",
            home.map_or_else(String::new, |h| format!(" and relay {h}"))
        ),
        None => "Connecting to Tor…".into(),
    }
}

// ---- updates ----

pub const HIDDEN_IP_UPDATES: &str = "Updates aren’t checked automatically while your IP is hidden.";
pub const CHECK_SHOWS_IP: &str = "Check now (shows your IP to GitHub)";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_press_becomes_the_saved_accelerator_and_reads_short() {
        let held = Held { ctrl: true, ..Held::default() };
        assert_eq!(accelerator("KeyV", held).as_deref(), Some("Control+KeyV"));
        assert_eq!(accelerator("F8", Held::default()).as_deref(), Some("F8"));
        let all = Held { ctrl: true, alt: true, shift: true, meta: true };
        assert_eq!(accelerator("Digit1", all).as_deref(), Some("Control+Alt+Shift+Super+Digit1"));
        assert_eq!(accelerator("ShiftLeft", held), None, "a modifier alone waits for its key");
        assert_eq!(accelerator("", held), None);
        assert_eq!(key_label(Some("Control+KeyV")), "Ctrl + V");
        assert_eq!(key_label(Some("Super+Digit3")), "Win + 3");
        assert_eq!(key_label(Some("Numpad1")), "Num 1");
        assert_eq!(key_label(None), "Set a key");
    }

    #[test]
    fn the_meter_maps_levels_onto_its_track() {
        assert_eq!(level_position(-100.0), 0.0);
        assert_eq!(level_position(0.0), 1.0);
        assert!((level_position(-45.0) - 0.5).abs() < 1e-6);
        assert_eq!(lit_bars(SILENT_DB), 0);
        assert_eq!(lit_bars(SCALE_MAX), METER_BARS);
        assert_eq!(lit_bars(-45.0), 20);
    }

    #[test]
    fn the_threshold_says_how_many_must_agree_and_follows_removals() {
        assert!(threshold_hint(1, 3).starts_with("Any one guardian"));
        assert_eq!(threshold_hint(2, 3), "Two of your three guardians must approve. One lost or unreachable guardian won’t lock you out.");
        assert_eq!(threshold_after_remove(3, 2), 2);
        assert_eq!(threshold_after_remove(2, 0), 1);
        assert!(guardians_savable(2, 2));
        assert!(!guardians_savable(0, 1));
        assert!(!guardians_savable(2, 3));
        assert_eq!(shared_label(0), "Contact");
        assert_eq!(shared_label(1), "1 shared server");
        assert_eq!(shared_label(2), "2 shared servers");
    }

    #[test]
    fn the_inbox_line_says_what_it_holds_or_why_not() {
        let up = InboxLine { reachable: true, serving: true, envelopes: 2, key_packages: 1, ..InboxLine::default() };
        assert_eq!(inbox_status_line(up, "3 KB"), "2 messages waiting · 3 KB · 1 key for new conversations");
        let empty = InboxLine { envelopes: 0, key_packages: 3, ..up };
        assert_eq!(inbox_status_line(empty, "0 B"), "Nothing waiting · 3 keys for new conversations");
        assert!(inbox_status_line(InboxLine::default(), "").starts_with("Not answering"));
        let own = InboxLine { reachable: true, own_device: true, ..InboxLine::default() };
        assert!(inbox_status_line(own, "").contains("Hold my own messages"));
        let theirs = InboxLine { reachable: true, ..InboxLine::default() };
        assert!(inbox_status_line(theirs, "").contains("Its owner"));
    }

    #[test]
    fn a_custom_relay_must_be_a_full_https_url_under_the_limit() {
        assert_eq!(check_custom_relay(" https://relay.example.org ", 0).as_deref(), Ok("https://relay.example.org/"));
        assert_eq!(check_custom_relay("relay.example.org", 0).unwrap_err(), "Enter a full URL, for example https://relay.example.org");
        assert_eq!(check_custom_relay("http://relay.example.org", 0).unwrap_err(), "A relay URL must use https.");
        assert_eq!(check_custom_relay("https://relay.example.org", MAX_CUSTOM_RELAYS).unwrap_err(), "Up to 16 custom relays.");
        let list = vec!["a".to_string()];
        assert_eq!(toggle(&list, "b"), vec!["a".to_string(), "b".to_string()]);
        assert!(toggle(&list, "a").is_empty());
    }

    #[test]
    fn relay_rows_and_the_status_grid_read_like_the_web_page() {
        assert_eq!(relay_source_text("hosted", Some("ada")), "Hosted by ada");
        assert_eq!(relay_source_text("public", None), "number0");
        assert_eq!(relay_source_text("custom", None), "Yours");
        assert_eq!(relay_state(true, true, true), "Off");
        assert_eq!(relay_state(false, true, true), "Home");
        assert_eq!(relay_state(false, false, false), "Not in use");
        assert_eq!(relay_latency(false, true, Some(42)), "42 ms");
        assert_eq!(relay_latency(false, true, None), "no reply yet");
        assert_eq!(relay_latency(true, true, Some(42)), "—");
        let mut by = BTreeMap::new();
        by.insert("dht".to_string(), 2);
        assert_eq!(format_dials(&by, 1, Some("dht"), Some(80)).as_deref(), Some("cache 0 · peer 0 · seeder 0 · lan 0 · dht 2 · open 0 · last dht, 80 ms · 1 failed"));
        assert_eq!(format_dials(&BTreeMap::new(), 0, None, None), None);
        assert_eq!(thousands(1_234_567), "1,234,567");
        assert_eq!(thousands(12), "12");
        let rows = net_rows(Some(DhtLine { size_estimate: 10_400.4, confidence: 0.876, firewalled: false }), 3, Some("euc1"), None);
        assert_eq!(rows[0].1, "≈ 10,400 nodes");
        assert_eq!(rows[1].1, "88%");
        assert_eq!(rows[2].1, "reachable");
        assert_eq!(rows[5].1, "no dials yet");
        assert_eq!(net_rows(None, 0, None, None)[0].1, "offline");
    }

    #[test]
    fn hide_my_ip_asks_first_and_says_what_it_does() {
        assert_eq!(IpChoice::of(false, true), IpChoice::Off);
        assert_eq!(IpChoice::of(true, false), IpChoice::Relays);
        assert_eq!(IpChoice::of(true, true), IpChoice::Tor);
        assert!(IpChoice::Relays.confirm("", true).contains("connection restarts"));
        assert!(IpChoice::Tor.confirm("127.0.0.1:9150", false).contains("at 127.0.0.1:9150"));
        assert!(IpChoice::Tor.confirm("", true).contains("built-in Tor"));
        assert_eq!(hide_ip_status(IpChoice::Relays, None, Some("euc1"), ""), "Connected through relay euc1. Peers can’t see your IP address; the relay can.");
        assert_eq!(hide_ip_status(IpChoice::Tor, None, None, ""), "Connecting to Tor…");
        let ok = TorLine { ok: Some(true), builtin: true, ..TorLine::default() };
        assert!(hide_ip_status(IpChoice::Tor, Some(&ok), Some("r"), "").starts_with("Connected through Tor and relay r."));
        let obsolete = TorLine { obsolete: true, ..TorLine::default() };
        assert!(hide_ip_status(IpChoice::Tor, Some(&obsolete), None, "").starts_with("Tor stopped: update Dissent."));
        let down = TorLine { ok: Some(false), builtin: false, socks: None, error: None, obsolete: false };
        assert_eq!(hide_ip_status(IpChoice::Tor, Some(&down), None, "127.0.0.1:9050"), "Can’t reach Tor at 127.0.0.1:9050: no answer. Nothing is sent until it can.");
    }
}
