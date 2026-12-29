//! Server and channel settings rules from the web UI (`server-settings.tsx`, `channel-settings.tsx`,
//! `create-channel-dialog.tsx`, `server-dialog.tsx`, `lib/banners.ts`, `lib/boosts.ts`): field limits, name cleaning,
//! the slowmode and visibility choices, trait slots and the banner presets. The limits are the engine's (in
//! characters), so a form refuses what replay would.

/// A server name.
pub const MAX_SERVER_NAME: usize = 64;
/// A server description.
pub const MAX_DESCRIPTION: usize = 300;
/// A trait label.
pub const MAX_TRAIT_LABEL: usize = 24;
/// Trait slots in the form.
pub const TRAIT_SLOTS: usize = 5;
/// A channel name.
pub const MAX_CHANNEL_NAME: usize = 64;
/// Most people in a voice channel (0 is no limit).
pub const MAX_USER_LIMIT: u32 = 99;
/// Lowest voice bitrate, kbps; the highest is the boost's `voice_kbps` (96 at level 0).
pub const MIN_BITRATE: u32 = 8;
pub const DEFAULT_VOICE_CAP: u32 = 96;

/// `text` cut to at most `max` characters, as an input's `maxLength` does.
pub fn take_chars(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

/// Text channel names follow Discord: lowercase, whitespace runs become one hyphen, other characters than letters,
/// digits, `_` and `-` are dropped. Voice names are kept as typed.
pub fn clean_channel_name(raw: &str, voice: bool) -> String {
    if voice {
        return raw.to_string();
    }
    let mut out = String::with_capacity(raw.len());
    let mut in_space = false;
    for c in raw.to_lowercase().chars() {
        if c.is_whitespace() {
            if !in_space {
                out.push('-');
            }
            in_space = true;
            continue;
        }
        in_space = false;
        if c.is_alphanumeric() || c == '_' || c == '-' {
            out.push(c);
        }
    }
    out
}

/// The name Create Server starts with.
pub fn default_server_name(display_name: &str) -> String {
    let who = if display_name.trim().is_empty() { "My" } else { display_name };
    take_chars(&format!("{who}'s server"), MAX_SERVER_NAME)
}

/// The slowmode choices: label and seconds, the engine's `SLOWMODE_STEPS`.
pub const SLOWMODE: [(&str, u32); 14] = [
    ("Off", 0),
    ("5s", 5),
    ("10s", 10),
    ("15s", 15),
    ("30s", 30),
    ("1m", 60),
    ("2m", 120),
    ("5m", 300),
    ("10m", 600),
    ("15m", 900),
    ("30m", 1800),
    ("1h", 3600),
    ("2h", 7200),
    ("6h", 21600),
];

pub fn slowmode_label(seconds: u32) -> String {
    SLOWMODE.iter().find(|(_, s)| *s == seconds).map_or_else(|| format!("{seconds}s"), |(l, _)| (*l).to_string())
}

/// A channel's content visibility: the engine's `default`, `spoiler`, `age`, with the form's title and help.
pub const VISIBILITY: [(&str, &str, &str); 3] = [
    ("default", "Default", "Messages in this channel are visible to everyone who can view it."),
    ("spoiler", "Spoiler Channel", "Messages and attachments are blurred until someone clicks to reveal them."),
    ("age", "Age-Restricted Channel", "People must confirm they are of age once before they can view this channel."),
];

/// One trait slot of the form: the emoji is optional.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Slot {
    pub emoji: String,
    pub label: String,
}

/// Five slots from the saved traits (emoji, label), the rest empty.
pub fn slots_of(traits: &[(String, String)]) -> Vec<Slot> {
    (0..TRAIT_SLOTS)
        .map(|i| traits.get(i).map(|(e, l)| Slot { emoji: e.clone(), label: l.clone() }).unwrap_or_default())
        .collect()
}

/// The traits the slots name: those with a label, in order, trimmed.
pub fn traits_of(slots: &[Slot]) -> Vec<(String, String)> {
    slots.iter().filter(|s| !s.label.trim().is_empty()).map(|s| (s.emoji.clone(), s.label.trim().to_string())).collect()
}

/// A slot with an emoji and no label is not a trait yet, and Save says so.
pub fn unlabelled(slot: &Slot) -> bool {
    !slot.emoji.is_empty() && slot.label.trim().is_empty()
}

/// The toast Save shows when a slot has an emoji and no label.
pub const UNLABELLED_TOAST: &str = "Give each trait with an emoji a label, or clear its emoji";
/// The toast Save shows for an empty name.
pub const EMPTY_NAME_TOAST: &str = "A server name cannot be empty";

/// The ten banner presets, by the id the engine stores: name and the two stops of the 135° gradient.
pub const BANNER_PRESETS: [(&str, u32, u32); 10] = [
    ("White", 0xf4f5f8, 0xc8ccd8),
    ("Pink", 0xf7a8d0, 0xd6489a),
    ("Red", 0xf58a7c, 0xc62a3a),
    ("Orange", 0xfbbf6a, 0xe0611d),
    ("Yellow", 0xfbe58a, 0xe2b21c),
    ("Purple", 0xc3a5f7, 0x6d3fd1),
    ("Blue", 0x8fc4fb, 0x2f62d8),
    ("Teal", 0x8ee8dc, 0x14958c),
    ("Green", 0xa6e7a0, 0x2b9a47),
    ("Dark", 0x4a4d57, 0x17181c),
];

/// "Level 2 · 3 relay hosts".
pub fn boost_label(level: u8, hosts: usize) -> String {
    format!("Level {level} · {hosts} relay host{}", if hosts == 1 { "" } else { "s" })
}

/// "1080p30".
pub fn video_label(height: u32, fps: u32) -> String {
    format!("{height}p{fps}")
}

/// The user limit's readout: ∞ for none.
pub fn user_limit_label(limit: u32) -> String {
    if limit == 0 { "∞".into() } else { limit.to_string() }
}

/// The history setting's choices: the engine's value and its label.
pub const HISTORY: [(&str, &str); 2] = [("since_join", "Messages after they joined"), ("all", "All past messages")];

/// Expiry choices for a new invite: label and milliseconds from now (`None` never expires).
pub const INVITE_EXPIRY: [(&str, Option<u64>); 6] = [
    ("Never", None),
    ("30 minutes", Some(30 * 60_000)),
    ("1 hour", Some(3_600_000)),
    ("6 hours", Some(6 * 3_600_000)),
    ("1 day", Some(86_400_000)),
    ("7 days", Some(7 * 86_400_000)),
];

/// How an invite's state reads in the list.
pub fn invite_state(revoked: bool, expires_ms: Option<u64>, uses: u32, now_ms: u64) -> String {
    let uses = format!("{uses} use{}", if uses == 1 { "" } else { "s" });
    if revoked {
        return format!("Revoked · {uses}");
    }
    match expires_ms {
        Some(t) if t <= now_ms => format!("Expired · {uses}"),
        Some(t) => format!("Expires in {} · {uses}", span_label(t - now_ms)),
        None => format!("Never expires · {uses}"),
    }
}

/// "5 minutes", "3 hours", "2 days": the largest whole unit.
pub fn span_label(ms: u64) -> String {
    let (n, unit) = if ms >= 86_400_000 {
        (ms / 86_400_000, "day")
    } else if ms >= 3_600_000 {
        (ms / 3_600_000, "hour")
    } else {
        ((ms / 60_000).max(1), "minute")
    };
    format!("{n} {unit}{}", if n == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_channel_names_are_cleaned_as_typed_and_voice_names_kept() {
        assert_eq!(clean_channel_name("Hello World", false), "hello-world");
        assert_eq!(clean_channel_name("a  \t b!?#c_d-é", false), "a-bc_d-é");
        assert_eq!(clean_channel_name("hello-worldLounge", true), "hello-worldLounge");
        assert_eq!(clean_channel_name("Voice Room", true), "Voice Room");
    }

    #[test]
    fn slowmode_has_fourteen_choices_from_off_to_six_hours() {
        assert_eq!(SLOWMODE.len(), 14);
        assert_eq!(SLOWMODE[0], ("Off", 0));
        assert_eq!(SLOWMODE[13], ("6h", 21600));
        assert_eq!(slowmode_label(60), "1m");
        assert_eq!(slowmode_label(7), "7s");
    }

    #[test]
    fn traits_skip_empty_slots_and_an_emoji_alone_is_flagged() {
        let mut slots = slots_of(&[("🪵".into(), "Woodwork".into())]);
        assert_eq!(slots.len(), TRAIT_SLOTS);
        slots[1].label = "  Games ".into();
        slots[2].emoji = "🎲".into();
        assert_eq!(traits_of(&slots), [("🪵".to_string(), "Woodwork".to_string()), (String::new(), "Games".to_string())]);
        assert!(unlabelled(&slots[2]) && !unlabelled(&slots[0]) && !unlabelled(&slots[3]));
    }

    #[test]
    fn labels_and_limits() {
        assert_eq!(default_server_name("Sami"), "Sami's server");
        assert_eq!(default_server_name(""), "My's server");
        assert_eq!(take_chars("ééé", 2), "éé");
        assert_eq!(boost_label(1, 1), "Level 1 · 1 relay host");
        assert_eq!(boost_label(0, 0), "Level 0 · 0 relay hosts");
        assert_eq!(video_label(1080, 30), "1080p30");
        assert_eq!(user_limit_label(0), "∞");
        assert_eq!(BANNER_PRESETS.len(), 10);
        assert_eq!(invite_state(false, None, 1, 0), "Never expires · 1 use");
        assert_eq!(invite_state(false, Some(3_600_000 * 3 + 5), 2, 0), "Expires in 3 hours · 2 uses");
        assert_eq!(invite_state(false, Some(5), 0, 10), "Expired · 0 uses");
        assert_eq!(invite_state(true, None, 0, 0), "Revoked · 0 uses");
        assert_eq!(span_label(10), "1 minute");
    }
}
