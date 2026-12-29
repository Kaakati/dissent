//! Profile colours (a port of the web UI's `lib/profile-theme.ts`): a person's primary and accent, drawn as a vertical
//! gradient behind their card. The colours come from other people, so each gradient stop is darkened until the card's
//! text passes WCAG AA on it, whatever was picked.

use serde_json::Value;

pub type Rgb = [u8; 3];

/// A person's two profile colours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProfileTheme {
    pub primary: Rgb,
    pub accent: Rgb,
}

/// The lightest text on a themed card: the name, and the muted text. Passing with the muted one passes with the
/// lighter ones.
pub const THEME_TEXT: &str = "#ffffff";
pub const THEME_MUTED: &str = "#e4e6ea";
// AA is 4.5. A renderer rounds each colour of a gradient, so the stops keep a little in hand.
const AA_TEXT: f64 = 4.6;

fn rgb_of(v: &Value) -> Option<Rgb> {
    let list = v.as_array().filter(|a| a.len() == 3)?;
    let mut out = [0u8; 3];
    for (slot, n) in out.iter_mut().zip(list) {
        // Only integers 0 to 255; 1.5, "1" and -1 are refused.
        *slot = n.as_u64().filter(|&n| n <= 255)? as u8;
    }
    Some(out)
}

/// The theme of a JSON view, or `None` for anything that is not exactly two RGB byte triples. `None` means the plain look.
pub fn valid_theme(raw: &Value) -> Option<ProfileTheme> {
    let obj = raw.as_object()?;
    Some(ProfileTheme { primary: rgb_of(obj.get("primary")?)?, accent: rgb_of(obj.get("accent")?)? })
}

/// `rgb(r g b)`.
pub fn css_rgb([r, g, b]: Rgb) -> String {
    format!("rgb({r} {g} {b})")
}

/// `#rrggbb`.
pub fn to_hex(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

/// A `#rrggbb` colour (any case), or `None`.
pub fn from_hex(hex: &str) -> Option<Rgb> {
    let digits = hex.strip_prefix('#').filter(|d| d.len() == 6 && d.chars().all(|c| c.is_ascii_hexdigit()))?;
    let byte = |k: usize| u8::from_str_radix(&digits[k..k + 2], 16).ok();
    Some([byte(0)?, byte(2)?, byte(4)?])
}

/// WCAG relative luminance.
pub fn luminance(c: Rgb) -> f64 {
    let lin = |n: u8| {
        let s = f64::from(n) / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
}

/// WCAG contrast ratio.
pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (x, y) = (luminance(a), luminance(b));
    let (hi, lo) = if x >= y { (x, y) } else { (y, x) };
    (hi + 0.05) / (lo + 0.05)
}

fn scale(c: Rgb, f: f64) -> Rgb {
    c.map(|n| (f64::from(n) * f).floor() as u8)
}

/// Linear mix of two colours, rounded per channel.
pub fn mix(a: Rgb, b: Rgb, t: f64) -> Rgb {
    let mut out = [0u8; 3];
    for i in 0..3 {
        let (x, y) = (f64::from(a[i]), f64::from(b[i]));
        // Math.round: halves round up.
        out[i] = (x + (y - x) * t + 0.5).floor() as u8;
    }
    out
}

/// The colour, darkened only as far as the muted text needs, keeping its hue.
pub fn readable_stop(c: Rgb) -> Rgb {
    let muted = from_hex(THEME_MUTED).expect("a valid constant");
    if contrast(c, muted) >= AA_TEXT {
        return c;
    }
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..12 {
        let f = (low + high) / 2.0;
        if contrast(scale(c, f), muted) >= AA_TEXT {
            low = f;
        } else {
            high = f;
        }
    }
    scale(c, low)
}

/// The colours a themed card is drawn with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemeColors {
    /// The gradient, top to bottom: both readable stops. Every colour between them passes too (luminance is convex
    /// along a straight line in sRGB, so a point between two passing stops is never lighter than the lighter one).
    pub top: Rgb,
    pub bottom: Rgb,
    /// The avatar's ring and the presence dot's: where the avatar sits, a quarter of the way down.
    pub ring: Rgb,
    /// The border follows the gradient in the colours as picked, lifted so a dark one still shows.
    pub edge_top: Rgb,
    pub edge_bottom: Rgb,
}

/// The two gradient stops.
pub fn gradient_stops(theme: &ProfileTheme) -> (Rgb, Rgb) {
    (readable_stop(theme.primary), readable_stop(theme.accent))
}

/// The colours of a card with this theme.
pub fn theme_colors(theme: &ProfileTheme) -> ThemeColors {
    let (top, bottom) = gradient_stops(theme);
    let white = [255, 255, 255];
    ThemeColors {
        top,
        bottom,
        ring: mix(top, bottom, 0.25),
        edge_top: mix(theme.primary, white, 0.3),
        edge_bottom: mix(theme.accent, white, 0.3),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const WHITE: Rgb = [255, 255, 255];
    const YELLOW: Rgb = [255, 255, 0];
    const AA: f64 = 4.5;

    #[test]
    fn text_passes_aa_across_the_whole_gradient_on_any_pair() {
        let channel = [0u8, 64, 128, 200, 255];
        let text = from_hex(THEME_TEXT).unwrap();
        let muted = from_hex(THEME_MUTED).unwrap();
        for &r in &channel {
            for &g in &channel {
                for &b in &channel {
                    let primary = [r, g, b];
                    for accent in [WHITE, YELLOW, [0, 0, 0], [255, 0, 0], primary] {
                        let (top, bottom) = gradient_stops(&ProfileTheme { primary, accent });
                        for k in 0..=8 {
                            let at = mix(top, bottom, f64::from(k) * 0.125);
                            assert!(contrast(at, muted) >= AA, "muted on {at:?} ({primary:?} to {accent:?})");
                            assert!(contrast(at, text) >= AA, "name on {at:?} ({primary:?} to {accent:?})");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_passing_colour_is_kept_and_a_bright_one_keeps_its_hue() {
        assert_eq!(readable_stop([10, 20, 90]), [10, 20, 90]);
        let [r, g, b] = readable_stop(YELLOW);
        assert_eq!(b, 0);
        assert_eq!(r, g);
        assert!(r > 60, "yellow stays a colour, not black: {r}");
        let grey = readable_stop(WHITE);
        assert!(grey[0] == grey[1] && grey[1] == grey[2] && grey[0] > 60, "white stays a mid grey: {grey:?}");
    }

    #[test]
    fn the_text_colours_are_the_ones_the_web_ui_tokens_use() {
        // The web UI's stylesheet, while it is in the tree.
        let css = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/desktop/ui-next/src/index.css");
        let Ok(css) = std::fs::read_to_string(css) else { return };
        assert!(css.contains(&format!("--profile-text: {THEME_TEXT};")));
        assert!(css.contains(&format!("--profile-muted: {THEME_MUTED};")));
    }

    #[test]
    fn anything_but_two_rgb_byte_triples_is_no_theme() {
        let good = json!([1, 2, 3]);
        for bad in [
            json!(null),
            json!("red"),
            json!({}),
            json!({ "primary": good }),
            json!({ "primary": "red;} body{display:none", "accent": good }),
            json!({ "primary": ["1);background:url(x)", 2, 3], "accent": good }),
            json!({ "primary": [1, 2], "accent": good }),
            json!({ "primary": [1, 2, 3, 4], "accent": good }),
            json!({ "primary": [256, 0, 0], "accent": good }),
            json!({ "primary": [-1, 0, 0], "accent": good }),
            json!({ "primary": [1.5, 0, 0], "accent": good }),
            json!({ "primary": ["1", "2", "3"], "accent": good }),
            json!({ "primary": { "length": 3, "0": 1, "1": 2, "2": 3 }, "accent": good }),
        ] {
            assert_eq!(valid_theme(&bad), None, "{bad}");
        }
        assert_eq!(
            valid_theme(&json!({ "primary": good, "accent": [255, 255, 255], "extra": "x" })),
            Some(ProfileTheme { primary: [1, 2, 3], accent: WHITE })
        );
    }

    #[test]
    fn the_colours_are_only_rgb_of_numbers() {
        let c = theme_colors(&ProfileTheme { primary: YELLOW, accent: WHITE });
        for value in [c.top, c.bottom, c.ring, c.edge_top, c.edge_bottom].map(css_rgb) {
            let inner = value.strip_prefix("rgb(").and_then(|v| v.strip_suffix(')')).unwrap();
            assert!(inner.split(' ').all(|n| n.parse::<u8>().is_ok()), "{value}");
        }
    }

    #[test]
    fn hex_round_trips_and_a_bad_one_is_refused() {
        assert_eq!(to_hex([255, 0, 10]), "#ff000a");
        assert_eq!(from_hex("#FF000A"), Some([255, 0, 10]));
        assert_eq!(from_hex("#ff00"), None);
        assert_eq!(from_hex("red"), None);
    }
}
