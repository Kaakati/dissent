//! A QR code of a link (`components/dialogs/qr-code.tsx`): dark modules on a white card, in dark and light mode alike,
//! since scanners need dark on light. The card adds 2 cells to the widget's own 2-cell quiet zone, so there are 4
//! cells of white all round, and cells are whole pixels so the modules stay crisp. Nothing is drawn when the text does
//! not fit in a QR code; the link is still there to copy.
//!
//! [`Qr`] keeps the encoded code. Areas hold one per code they show, call [`Qr::set`] in `update` when the text may
//! have changed (it encodes only on a change), and draw it with [`Qr::view`]; `view` never encodes.

use iced::widget::{container, qr_code, Id};
use iced::{Border, Element};

use super::palette::{Mode, LIGHT};
use super::{tokens, Palette};

/// The side of the white card, at most, for codes up to version 6 (`size-[168px]`). Longer texts get 2 px cells and
/// a larger card rather than blurred ones.
pub const SIZE: f32 = 168.0;
/// The id of every QR card, for tests.
pub const ID: &str = "qr-code";
/// The quiet cells `qr_code` draws itself, and the ones the card adds.
const WIDGET_QUIET: usize = 2;
const CARD_QUIET: usize = 2;

/// An encoded QR code and the text it encodes.
#[derive(Debug, Default)]
pub struct Qr {
    text: String,
    /// Boxed: the data holds a draw cache, and states keep a `Qr` beside small fields.
    code: Option<Box<(qr_code::Data, usize)>>,
    /// How many times a text was encoded.
    builds: u32,
}

impl Clone for Qr {
    /// Encodes again: the encoded data holds a draw cache and is not `Clone`. Areas never clone state in `view`.
    fn clone(&self) -> Self {
        Self::of(&self.text)
    }
}

impl Qr {
    /// A code of `text`, encoded now.
    pub fn of(text: &str) -> Self {
        let mut qr = Self::default();
        qr.set(text);
        qr
    }

    /// Shows `text` (empty: nothing). Encodes only when it differs from the text shown.
    pub fn set(&mut self, text: &str) {
        if text == self.text {
            return;
        }
        self.text = text.to_string();
        self.code = None;
        if text.is_empty() {
            return;
        }
        self.builds += 1;
        match encode(text) {
            Ok(code) => self.code = Some(Box::new(code)),
            Err(e) => tracing::debug!(error = %e, len = text.len(), "no QR code for this text"),
        }
    }

    /// The text the code encodes ("" for none).
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Whether there is a code to draw.
    pub fn is_some(&self) -> bool {
        self.code.is_some()
    }

    /// How many times a text was encoded.
    pub fn builds(&self) -> u32 {
        self.builds
    }

    /// The code on its white card, or `None` when there is none.
    pub fn view<'a, M: 'a>(&'a self) -> Option<Element<'a, M>> {
        let (data, width) = &**self.code.as_ref()?;
        let cell = cell_size(*width);
        let code = qr_code(data).cell_size(cell).style(|_| qr_code::Style { cell: LIGHT.text_strong, background: LIGHT.chat });
        let card = container(code).id(Id::new(ID)).padding(cell * CARD_QUIET as f32).style(|t| {
            let p = Palette::of(t);
            container::Style {
                background: Some(LIGHT.chat.into()),
                // On a light surface the white card needs an edge; on a dark one the white is the edge.
                border: Border { color: p.border, width: if p.mode == Mode::Light { 1.0 } else { 0.0 }, radius: tokens::R2.into() },
                ..Default::default()
            }
        });
        Some(card.into())
    }
}

/// Encodes `text` at error correction M in the smallest version that holds it (as `qr_code::Data::new` does), and
/// returns it with its width in cells, which `Data` keeps to itself.
fn encode(text: &str) -> Result<(qr_code::Data, usize), qr_code::Error> {
    let version = qrcode::bits::encode_auto(text.as_bytes(), qrcode::EcLevel::M)?.version();
    // encode_auto picks only normal versions.
    let qrcode::Version::Normal(v) = version else { return Err(qr_code::Error::InvalidVersion) };
    let n = u8::try_from(v).map_err(|_| qr_code::Error::InvalidVersion)?;
    let data = qr_code::Data::with_version(text, qr_code::Version::Normal(n), qr_code::ErrorCorrection::Medium)?;
    Ok((data, version.width() as usize))
}

/// Whole-pixel cells that keep the card (code and 4 quiet cells a side) within [`SIZE`], and at least 2 px.
fn cell_size(width: usize) -> f32 {
    let side = width + 2 * (WIDGET_QUIET + CARD_QUIET);
    (SIZE / side as f32).floor().max(2.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_is_built_once_per_text_change() {
        let mut qr = Qr::default();
        assert!(!qr.is_some() && qr.builds() == 0, "nothing until there is a text");
        qr.set("dissent://contact/abc");
        assert!(qr.is_some());
        assert_eq!(qr.builds(), 1);
        for _ in 0..5 {
            qr.set("dissent://contact/abc");
        }
        assert_eq!(qr.builds(), 1, "the same text is not encoded again");
        qr.set("dissent://contact/xyz");
        assert_eq!((qr.builds(), qr.text()), (2, "dissent://contact/xyz"));
        qr.set("");
        assert!(!qr.is_some());
        assert_eq!(qr.builds(), 2, "clearing encodes nothing");
    }

    #[test]
    fn the_width_matches_the_version_and_cells_are_whole_pixels() {
        let (_, width) = encode("dissent://contact/dsu1x").unwrap();
        assert_eq!((width - 17) % 4, 0, "a normal version's width");
        let cell = cell_size(width);
        assert_eq!(cell.fract(), 0.0);
        assert!(cell * (width + 8) as f32 <= SIZE);
        assert_eq!(cell_size(177), 2.0, "the largest code gets 2 px cells");
    }

    #[test]
    fn text_too_long_for_a_code_shows_none() {
        let qr = Qr::of(&"x".repeat(8000));
        assert!(!qr.is_some());
        assert!(qr.view::<()>().is_none());
    }

    #[test]
    fn the_modules_are_dark_on_light_in_both_modes() {
        assert!(super::super::palette::contrast(LIGHT.text_strong, LIGHT.chat) >= 15.0);
    }
}
