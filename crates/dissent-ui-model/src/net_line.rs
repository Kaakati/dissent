//! The title bar's network line (`components/network/format.ts` and `net-status.tsx` in the old web UI): the visible
//! pieces, the tooltip lines with the full numbers, whether the node is connected, and how the line gives up pieces
//! when the bar is short of room.

use crate::settings::thousands;

/// A DHT lookup walks several hops, so it is far slower than a ping. Calibrated on a real network (20 lookups, a
/// median of 2.5 s and a 90th percentile of 2.9 s): up to 3 s is normal, 3 to 5 s a warning, over 5 s slow.
const LOOKUP_NORMAL_MS: u64 = 3000;
const LOOKUP_SLOW_MS: u64 = 5000;
/// A relay's round trip is a ping: under 150 ms is normal, 150 to 400 ms a warning, over 400 ms slow.
const PING_NORMAL_MS: u64 = 150;
const PING_SLOW_MS: u64 = 400;

/// What the line is made from: the engine's network status, with the newest latency readings already applied.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NetInput<'a> {
    /// `None` when the DHT is offline.
    pub dht: Option<DhtReading>,
    pub peers: usize,
    /// The home relay's host, when there is one.
    pub relay: Option<&'a str>,
    pub relay_ms: Option<u64>,
    /// "resolved via …", from `settings::format_dials`.
    pub dials: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DhtReading {
    pub size_estimate: f64,
    pub confidence: f64,
    pub firewalled: bool,
    /// The median of the last lookups.
    pub latency_ms: Option<u64>,
}

/// Which piece of the line a segment is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetKey {
    Dht,
    Lookup,
    Reach,
    Peers,
    Relay,
    Ping,
}

/// How a latency reads: normal text takes no colour, so the bar stays quiet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Normal,
    Warn,
    Slow,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NetSegment {
    pub key: NetKey,
    pub text: String,
    /// A shorter form the line falls back to before it drops the segment ("DHT" for "DHT 9.2M nodes").
    pub short: Option<String>,
    pub tone: Tone,
}

impl NetSegment {
    fn new(key: NetKey, text: impl Into<String>) -> Self {
        Self { key, text: text.into(), short: None, tone: Tone::Normal }
    }
}

/// The line: its segments in order (joined with [`SEPARATOR`]), the tooltip lines, and whether the node is connected
/// (the status dot is green, otherwise grey).
#[derive(Clone, Debug, PartialEq)]
pub struct NetView {
    pub segments: Vec<NetSegment>,
    pub lines: Vec<String>,
    pub ok: bool,
}

pub const SEPARATOR: &str = " · ";

/// What a step of [`FIT_STEPS`] does to its segment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    Short,
    Gone,
}

/// How the line makes room, one step at a time: the node count shortens first, then reachability, the lookup time, the
/// peer count and the relay round trip go. The relay host goes last; "DHT" and its dot always stay.
pub const FIT_STEPS: [(NetKey, Fit); 6] =
    [(NetKey::Dht, Fit::Short), (NetKey::Reach, Fit::Gone), (NetKey::Lookup, Fit::Gone), (NetKey::Peers, Fit::Gone), (NetKey::Ping, Fit::Gone), (NetKey::Relay, Fit::Gone)];

fn tone(ms: Option<u64>, normal: u64, slow: u64) -> Tone {
    match ms {
        Some(ms) if ms > slow => Tone::Slow,
        Some(ms) if ms > normal => Tone::Warn,
        _ => Tone::Normal,
    }
}

/// "2.5 s lookup" for a lookup of a second or more ("850 ms lookup" below), or a dash when there is no reading.
pub fn lookup_text(ms: Option<u64>) -> String {
    match ms {
        None => "—".into(),
        Some(ms) if ms >= 1000 => format!("{:.1} s lookup", ms as f64 / 1000.0),
        Some(ms) => format!("{ms} ms lookup"),
    }
}

/// "42 ms" for a relay round trip, or a dash.
pub fn ping_text(ms: Option<u64>) -> String {
    ms.map_or_else(|| "—".into(), |ms| format!("{ms} ms"))
}

fn ip_like(host: &str) -> bool {
    let h = host.trim_start_matches('[').trim_end_matches(']');
    h.parse::<std::net::IpAddr>().is_ok()
}

/// Only the relay's host, never an address; `None` when the value has no usable hostname.
pub fn relay_host(relay: Option<&str>) -> Option<String> {
    let relay = relay?.trim();
    let rest = relay.split_once("://").map_or(relay, |(_, r)| r);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let authority = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    let host = if authority.starts_with('[') {
        authority.split_once(']').map_or(authority, |(h, _)| h).trim_start_matches('[')
    } else {
        authority.split(':').next().unwrap_or("")
    };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    (!host.is_empty() && !ip_like(&host)).then_some(host)
}

/// The relay's short name for the bar: its first label ("use1-1" for use1-1.relay.n0.iroh.network).
pub fn relay_short_name(host: &str) -> &str {
    host.split('.').next().filter(|s| !s.is_empty()).unwrap_or(host)
}

/// "9.2M", "12.5K" or the count itself.
pub fn count_text(n: f64) -> String {
    if n >= 1e6 {
        format!("{:.1}M", n / 1e6)
    } else if n >= 1e3 {
        format!("{:.1}K", n / 1e3)
    } else {
        format!("{}", n.round().max(0.0) as u64)
    }
}

/// The line for `input`.
pub fn format_net(input: &NetInput) -> NetView {
    let host = relay_host(input.relay);
    let dials_line = input.dials.as_ref().map(|d| format!("resolved via {d}"));
    let peers = format!("{} peers", input.peers);
    let Some(dht) = input.dht else {
        return NetView {
            segments: vec![NetSegment::new(NetKey::Dht, "DHT offline"), NetSegment::new(NetKey::Peers, peers.clone())],
            lines: [Some(format!("DHT offline{SEPARATOR}{peers}")), dials_line].into_iter().flatten().collect(),
            ok: false,
        };
    };
    let reach = if dht.firewalled { "firewalled" } else { "reachable" };
    let mut segments = vec![
        NetSegment { short: Some("DHT".into()), ..NetSegment::new(NetKey::Dht, format!("DHT {} nodes", count_text(dht.size_estimate))) },
        NetSegment { tone: tone(dht.latency_ms, LOOKUP_NORMAL_MS, LOOKUP_SLOW_MS), ..NetSegment::new(NetKey::Lookup, lookup_text(dht.latency_ms)) },
        NetSegment::new(NetKey::Reach, reach),
        NetSegment::new(NetKey::Peers, peers.clone()),
    ];
    if let Some(h) = &host {
        segments.push(NetSegment::new(NetKey::Relay, format!("relay {}", relay_short_name(h))));
        if input.relay_ms.is_some() {
            segments.push(NetSegment { tone: tone(input.relay_ms, PING_NORMAL_MS, PING_SLOW_MS), ..NetSegment::new(NetKey::Ping, ping_text(input.relay_ms)) });
        }
    }
    let size = thousands(dht.size_estimate.round().max(0.0) as u64);
    let confidence = (dht.confidence * 100.0).round() as i64;
    let mut title = vec![format!("DHT size estimate {size} nodes"), format!("confidence {confidence}%"), reach.to_string(), peers];
    if let Some(h) = &host {
        title.push(format!("relay {h}"));
    }
    let latency_line = match dht.latency_ms {
        None => "DHT lookup time: no lookup has been answered yet.".to_string(),
        Some(ms) => format!("DHT lookup time: {ms} ms, the median of the last lookups (about two minutes). Under 3 s is normal, 3 to 5 s is a warning, over 5 s is slow."),
    };
    let relay_line = host.as_ref().and(input.relay_ms).map(|ms| format!("Relay round trip: {}.", ping_text(Some(ms))));
    NetView { segments, lines: [Some(title.join(SEPARATOR)), Some(latency_line), relay_line, dials_line].into_iter().flatten().collect(), ok: true }
}

/// The segments shown after the first `steps` of [`FIT_STEPS`]: shortened or left out.
pub fn fitted(segments: &[NetSegment], steps: usize) -> Vec<NetSegment> {
    let applied = &FIT_STEPS[..steps.min(FIT_STEPS.len())];
    segments
        .iter()
        .filter_map(|seg| match applied.iter().find(|(k, _)| *k == seg.key).map(|(_, f)| *f) {
            None => Some(seg.clone()),
            Some(Fit::Gone) => None,
            Some(Fit::Short) => Some(NetSegment { text: seg.short.clone().unwrap_or_else(|| seg.text.clone()), short: None, ..seg.clone() }),
        })
        .collect()
}

/// The fewest steps that make the line fit `room` px, given each text's width (`dot` px for the dot and its gap). All of
/// them when even the last form does not fit; the line then clips rather than overlap the controls.
pub fn steps_to_fit(segments: &[NetSegment], room: f32, dot: f32, width: impl Fn(&str) -> f32) -> usize {
    let sep = width(SEPARATOR);
    (0..=FIT_STEPS.len())
        .find(|&steps| {
            let shown = fitted(segments, steps);
            let total = dot + shown.iter().enumerate().map(|(i, s)| width(&s.text) + if i > 0 { sep } else { 0.0 }).sum::<f32>();
            total <= room
        })
        .unwrap_or(FIT_STEPS.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> NetInput<'static> {
        NetInput {
            dht: Some(DhtReading { size_estimate: 9_200_000.0, confidence: 0.81, firewalled: false, latency_ms: Some(2500) }),
            peers: 3,
            relay: Some("use1-1.relay.n0.iroh.network"),
            relay_ms: Some(42),
            dials: None,
        }
    }

    fn line(v: &NetView) -> String {
        v.segments.iter().map(|s| s.text.as_str()).collect::<Vec<_>>().join(SEPARATOR)
    }

    #[test]
    fn the_line_reads_as_the_web_ui_did() {
        let v = format_net(&input());
        assert!(v.ok);
        assert_eq!(line(&v), "DHT 9.2M nodes · 2.5 s lookup · reachable · 3 peers · relay use1-1 · 42 ms");
        assert_eq!(v.lines[0], "DHT size estimate 9,200,000 nodes · confidence 81% · reachable · 3 peers · relay use1-1.relay.n0.iroh.network");
        assert_eq!(v.lines[2], "Relay round trip: 42 ms.");
    }

    #[test]
    fn an_offline_dht_says_so_with_a_grey_dot() {
        let v = format_net(&NetInput { dht: None, peers: 0, ..input() });
        assert!(!v.ok);
        assert_eq!(line(&v), "DHT offline · 0 peers");
    }

    #[test]
    fn latencies_take_their_tone() {
        assert_eq!(lookup_text(Some(850)), "850 ms lookup");
        assert_eq!(lookup_text(None), "—");
        let slow = format_net(&NetInput { relay_ms: Some(500), dht: Some(DhtReading { latency_ms: Some(3500), ..input().dht.unwrap() }), ..input() });
        assert_eq!(slow.segments[1].tone, Tone::Warn);
        assert_eq!(slow.segments.last().unwrap().tone, Tone::Slow);
    }

    #[test]
    fn the_relay_shows_a_host_never_an_address() {
        assert_eq!(relay_host(Some("https://euc1-1.relay.n0.iroh.network./")).as_deref(), Some("euc1-1.relay.n0.iroh.network"));
        assert_eq!(relay_host(Some("203.0.113.9")), None);
        assert_eq!(relay_host(Some("[2001:db8::1]:443")), None);
        let v = format_net(&NetInput { relay: Some("10.0.0.1"), ..input() });
        assert!(v.segments.iter().all(|s| s.key != NetKey::Relay && s.key != NetKey::Ping));
    }

    #[test]
    fn a_short_bar_gives_up_pieces_in_order() {
        let v = format_net(&input());
        let w = |t: &str| t.chars().count() as f32;
        let full = steps_to_fit(&v.segments, 1000.0, 2.0, w);
        assert_eq!(full, 0);
        let one = fitted(&v.segments, 1);
        assert_eq!(one[0].text, "DHT");
        let tight = steps_to_fit(&v.segments, 5.0, 2.0, w);
        assert_eq!(tight, FIT_STEPS.len());
        assert_eq!(line(&NetView { segments: fitted(&v.segments, FIT_STEPS.len()), lines: vec![], ok: true }), "DHT");
        let some = steps_to_fit(&v.segments, 40.0, 2.0, w);
        assert!(some > 0 && some < FIT_STEPS.len(), "{some}");
    }
}
